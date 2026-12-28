//! Changing what an archive holds: delete, rename, move, new folder.
//!
//! Each change is one [`Rewrite`]: planned from the tree, then at most four
//! runs of 7zz on a copy:
//!
//! 1. `rn`: when something is replaced, what moves first steps aside (it may
//!    lie inside what it replaces);
//! 2. `d`: what is deleted or replaced goes;
//! 3. `a`: empty folders, for a new one or to keep a folder that only existed
//!    through the entries that left it;
//! 4. `rn`: everything takes its final name.
//!
//! What macOS stores beside a file for its attributes (`._name`, and the
//! `__MACOSX` folder the Finder's own ZIPs have) follows it: hidden from the
//! list, it would otherwise stay behind, with the name of a deleted file.
//!
//! Docs: engine.md (« Editing »).

use std::collections::{BTreeSet, HashSet};

use crate::archive::Archive;
use crate::engine::{CancellationToken, Engine, Progress};
use crate::error::{AppError, Result};
use crate::extract::{Reporter, top_level};
use crate::listing::EntryKind;
use crate::names;
use crate::rewrite::{Arrivals, Pair, Rewrite, Updated, join, node_info, temporary, updatable};
use crate::secret::Password;
use crate::staging::Journal;
use crate::tree::{NodeId, Tree};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Delete { nodes: Vec<NodeId> },
    Rename { node: NodeId, name: String },
    Move { nodes: Vec<NodeId>, into: NodeId },
    NewFolder { into: NodeId, name: String },
}

pub struct Request<'a> {
    pub archive: &'a Archive,
    pub change: &'a Change,
    /// Needed when the names are hidden, and to delete from an encrypted 7z,
    /// whose files are compressed together.
    pub password: Option<&'a Password>,
}

/// Everything that can be refused before anything is written.
pub fn check(request: &Request) -> Result<()> {
    let archive = request.archive;
    let tree = &archive.tree;
    if !updatable(archive) {
        return Err(AppError::io(
            "edit",
            "this kind of archive cannot be changed",
        ));
    }
    let folder = |id: NodeId| match tree.get(id) {
        Some(node) if node.kind == EntryKind::Dir => Ok(()),
        _ => Err(AppError::io("edit", "not a folder of the archive")),
    };
    let entries = |ids: &[NodeId]| {
        if ids.is_empty()
            || ids
                .iter()
                .any(|&id| id == NodeId::ROOT || tree.get(id).is_none())
        {
            return Err(AppError::io("edit", "not an entry of the archive"));
        }
        Ok(())
    };
    match request.change {
        Change::Delete { nodes } => entries(nodes)?,
        Change::Rename { node, name } => {
            entries(std::slice::from_ref(node))?;
            free(tree, tree.node(*node).parent, name, Some(*node))?;
        }
        Change::NewFolder { into, name } => {
            folder(*into)?;
            free(tree, *into, name, None)?;
        }
        Change::Move { nodes, into } => {
            entries(nodes)?;
            folder(*into)?;
            let above: HashSet<NodeId> = tree.breadcrumb(*into).iter().map(|c| c.id).collect();
            if let Some(id) = nodes.iter().find(|id| above.contains(id)) {
                return Err(AppError::IntoItself {
                    name: tree.node(*id).name.to_string(),
                });
            }
        }
    }
    archive.check_unchanged()?;
    let reads_data = matches!(request.change, Change::Delete { .. } | Change::Move { .. })
        && archive.format == "7z"
        && archive.content_encrypted;
    if (archive.names_hidden || reads_data) && request.password.is_none() {
        return Err(AppError::PasswordRequired);
    }
    Ok(())
}

/// A name that can be given to an entry of `folder` (`itself`, renamed).
fn free<'n>(tree: &Tree, folder: NodeId, name: &'n str, itself: Option<NodeId>) -> Result<&'n str> {
    let name = names::typed(name).ok_or(AppError::InvalidName)?;
    let taken = tree
        .node(folder)
        .children
        .iter()
        .any(|&id| Some(id) != itself && names::same(&tree.node(id).name, name));
    if taken {
        return Err(AppError::NameTaken {
            name: name.to_owned(),
        });
    }
    Ok(name)
}

/// What a change comes down to, as paths of the archive.
#[derive(Default)]
struct Plan {
    /// Deleted, with what follows them.
    delete: Vec<NodeId>,
    /// Moved or renamed: each entry and its new path.
    moves: Vec<(NodeId, Vec<u8>)>,
    folders: Vec<Vec<u8>>,
    /// What the user sees change: the count, and what to select.
    count: u32,
    items: Vec<Vec<u8>>,
    skipped: u32,
}

/// Applies the change. `reporter` is asked about conflicts (a move) and
/// receives the progress, without names: 7zz mostly copies what stays.
pub async fn edit(
    engine: &Engine,
    request: &Request<'_>,
    journal: &Journal,
    reporter: &mut impl Reporter,
    cancel: &CancellationToken,
) -> Result<Updated> {
    check(request)?;
    let archive = request.archive;
    let tree = &archive.tree;
    let plan = plan(archive, request.change, reporter).await?;
    if plan.count == 0 {
        return Ok(Updated::nothing(plan.skipped));
    }

    let work = Rewrite::begin(engine, archive, request.password, journal, cancel).await?;
    let mut on_progress = |p: Progress| reporter.progress(Progress { current: None, ..p });

    let mut moves: Vec<Pair> = plan
        .moves
        .iter()
        .map(|(id, to)| (work.path_of(*id), to.clone()))
        .collect();
    if !plan.delete.is_empty() && !moves.is_empty() {
        let aside: Vec<Pair> = moves
            .iter_mut()
            .enumerate()
            .map(|(i, (from, _))| {
                let waiting = temporary("moving", i);
                (std::mem::replace(from, waiting.clone()), waiting)
            })
            .collect();
        work.rename(&aside, None).await?;
    }
    let gone: Vec<Vec<u8>> = plan.delete.iter().map(|&id| work.path_of(id)).collect();
    work.delete(&gone, Some(&mut on_progress)).await?;
    moves.extend(work.add_folders(&plan.folders).await?);
    work.rename(&moves, Some(&mut on_progress)).await?;

    let moved: Vec<Pair> = plan
        .moves
        .iter()
        .map(|(id, to)| (tree.path(*id), to.clone()))
        .collect();
    let left: Vec<Vec<u8>> = plan
        .delete
        .iter()
        .map(|&id| tree.path(id))
        .chain(moved.iter().map(|(from, _)| from.clone()))
        // a folder kept once empty
        .filter(|path| !plan.folders.contains(path))
        .collect();
    let there: Vec<Vec<u8>> = moved
        .iter()
        .map(|(_, to)| to.clone())
        .chain(plan.folders)
        .collect();
    let fresh = work.commit(&left, &there).await?;
    Ok(Updated {
        archive: Some(fresh),
        count: plan.count,
        skipped: plan.skipped,
        items: plan.items,
        moved,
    })
}

async fn plan(archive: &Archive, change: &Change, reporter: &mut impl Reporter) -> Result<Plan> {
    let tree = &archive.tree;
    let mut plan = Plan::default();
    match change {
        Change::Delete { nodes } => {
            let nodes = top_level(tree, NodeId::ROOT, nodes);
            plan.count = nodes.len() as u32;
            plan.delete = with_companions(tree, &nodes);
            plan.folders = emptied(tree, &plan.delete, None);
        }
        Change::Rename { node, name } => {
            let name = names::typed(name).ok_or(AppError::InvalidName)?;
            if *name != *tree.node(*node).name {
                let folder = tree.path(tree.node(*node).parent);
                plan.items = vec![join(&folder, name.as_bytes())];
                plan.moves = moved_along(tree, *node, &folder, name.as_bytes(), &HashSet::new());
                plan.count = 1;
            }
        }
        Change::NewFolder { into, name } => {
            let name = names::typed(name).ok_or(AppError::InvalidName)?;
            plan.folders = vec![join(&tree.path(*into), name.as_bytes())];
            plan.items.clone_from(&plan.folders);
            plan.count = 1;
        }
        Change::Move { nodes, into } => {
            let folder = tree.path(*into);
            let nodes = top_level(tree, NodeId::ROOT, nodes);
            let chosen: HashSet<NodeId> = nodes.iter().copied().collect();
            let mut arrivals = Arrivals::new(archive, *into, None);
            for id in nodes {
                let node = tree.node(id);
                // already there: nothing to do, as in the Finder
                if node.parent == *into {
                    continue;
                }
                let settled = arrivals
                    .settle(&node.raw, &node.name, node_info(tree, id), reporter)
                    .await?;
                if let Some(name) = settled {
                    plan.items.push(join(&folder, &name));
                    plan.moves
                        .extend(moved_along(tree, id, &folder, &name, &chosen));
                    plan.count += 1;
                }
            }
            plan.skipped = arrivals.skipped;
            // what stands where an entry moves to is either replaced…
            plan.delete = with_companions(tree, &arrivals.replaced);
            // …or a companion left there by something else: replaced too
            let leaving: HashSet<NodeId> = plan
                .moves
                .iter()
                .map(|(id, _)| *id)
                .chain(plan.delete.iter().copied())
                .collect();
            let targets: Vec<NodeId> = plan
                .moves
                .iter()
                .filter_map(|(_, to)| tree.find(to))
                .filter(|id| !leaving.contains(id))
                .collect();
            plan.delete.extend(targets);
            let left: Vec<NodeId> = plan
                .moves
                .iter()
                .map(|(id, _)| *id)
                .chain(plan.delete.iter().copied())
                .collect();
            plan.folders = emptied(tree, &left, Some(*into));
        }
    }
    Ok(plan)
}

/// What macOS stores beside `id`, and what it is called beside `name` in
/// `folder` instead.
fn companions(tree: &Tree, id: NodeId, folder: &[u8], name: &[u8]) -> Vec<(NodeId, Vec<u8>)> {
    const STORE: &[u8] = b"__MACOSX";
    let node = tree.node(id);
    let from = tree.path(node.parent);
    let is_store = |path: &[u8]| path.split(|b| *b == b'/').next() == Some(STORE);
    if names::is_mac_extra(&node.name, node.kind == EntryKind::Dir) || is_store(&from) {
        return Vec::new();
    }
    let attributes = |name: &[u8]| [b"._", name].concat();
    let stored = |folder: &[u8]| join(STORE, folder);
    let trimmed = |path: Vec<u8>| match path.strip_suffix(b"/") {
        Some(path) => path.to_vec(),
        None => path,
    };
    let (from_store, to_store) = (trimmed(stored(&from)), trimmed(stored(folder)));
    [
        (
            join(&from, &attributes(&node.raw)),
            join(folder, &attributes(name)),
        ),
        (
            join(&from_store, &attributes(&node.raw)),
            join(&to_store, &attributes(name)),
        ),
        (join(&from_store, &node.raw), join(&to_store, name)),
    ]
    .into_iter()
    .filter_map(|(from, to)| Some((tree.find(&from)?, to)))
    .collect()
}

/// `id` under its new name, and its companions unless they are `chosen` too.
fn moved_along(
    tree: &Tree,
    id: NodeId,
    folder: &[u8],
    name: &[u8],
    chosen: &HashSet<NodeId>,
) -> Vec<(NodeId, Vec<u8>)> {
    let mut moves = vec![(id, join(folder, name))];
    moves.extend(
        companions(tree, id, folder, name)
            .into_iter()
            .filter(|(id, _)| !chosen.contains(id)),
    );
    moves
}

fn with_companions(tree: &Tree, nodes: &[NodeId]) -> Vec<NodeId> {
    let mut all: Vec<NodeId> = nodes
        .iter()
        .flat_map(|&id| {
            let beside = companions(tree, id, b"", b"").into_iter().map(|(id, _)| id);
            std::iter::once(id).chain(beside)
        })
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Folders without an entry of their own that `leaving` empties: they would
/// vanish with their last item, which no one asked for. Not `into`, which
/// something else fills, nor macOS's own `__MACOSX`.
fn emptied(tree: &Tree, leaving: &[NodeId], into: Option<NodeId>) -> Vec<Vec<u8>> {
    let gone: HashSet<NodeId> = leaving.iter().copied().collect();
    let parents: BTreeSet<NodeId> = leaving.iter().map(|&id| tree.node(id).parent).collect();
    parents
        .into_iter()
        .filter(|&id| id != NodeId::ROOT && Some(id) != into)
        .filter(|&id| {
            let node = tree.node(id);
            node.implicit && node.children.iter().all(|child| gone.contains(child))
        })
        .filter(|&id| {
            tree.breadcrumb(id)
                .iter()
                .all(|crumb| !gone.contains(&crumb.id) && crumb.name != "__MACOSX")
        })
        .map(|id| tree.path(id))
        .collect()
}
