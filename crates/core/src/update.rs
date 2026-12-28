//! Adding files and folders to an archive, into one of its folders.
//!
//! 7zz adds only at an archive's root, each item under its own name, so:
//!
//! 1. Conflicts are settled first, item by item, as in the Finder: replace
//!    (a folder too, whole), keep both (`name 2`), or skip.
//! 2. The archive is copied into a [`Staging`] folder next to it (a clone on
//!    APFS), and only the copy changes:
//!    1. `d`: what is replaced is deleted;
//!    2. `rn`: root items named like an incoming item step aside;
//!    3. `a`: the items are added at the root, run from their own folder;
//!    4. `rn`: they move into the target folder under their final names, and
//!       what stepped aside comes back.
//! 3. The copy takes the archive's place with a rename.
//!
//! Whatever fails or is cancelled, the archive is never left half updated:
//! the staging folder goes, the archive stays as it was. Docs: engine.md
//! (« Adding »).

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::archive::{Access, Archive};
use crate::create::{display_name, mac_exclusions, unreadable};
use crate::engine::{CancellationToken, Engine, Progress, RunOptions, Status};
use crate::error::{AppError, Result};
use crate::extract::{Conflict, ConflictChoice, ItemInfo, Reporter, info, numbered};
use crate::listing::EntryKind;
use crate::names;
use crate::secret::Password;
use crate::staging::{Journal, Staging};
use crate::tree::{NodeId, RowKind, Tree};

/// Formats 7zz writes in place. A compressed tarball would be rewritten
/// whole; RAR, ISO, DMG and the others are read-only for 7zz.
const UPDATABLE: [&str; 3] = ["zip", "7z", "tar"];

/// Whether files can be added to `archive`. Not to one 7zz read with a
/// warning (damaged, truncated): rewriting it could lose what it still holds.
pub fn updatable(archive: &Archive) -> bool {
    archive.access == Access::Direct
        && UPDATABLE.contains(&archive.format.as_str())
        && archive.warning.is_none()
}

pub struct Request<'a> {
    pub archive: &'a Archive,
    /// Files and folders, added under their own names.
    pub sources: &'a [PathBuf],
    /// The folder of the archive they go into.
    pub into: NodeId,
    /// The archive's, when it has encrypted entries: added items are
    /// encrypted with it too (AES-256 in a ZIP, names too in a 7z that hides them).
    pub password: Option<&'a Password>,
    /// Leave out what only macOS uses, as when creating.
    pub exclude_mac: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Added {
    /// Items added (folders count as one).
    pub added: u32,
    pub skipped: u32,
}

/// Everything that can be refused before anything is written.
pub fn check(request: &Request) -> Result<()> {
    let archive = request.archive;
    if !updatable(archive) {
        return Err(AppError::io(
            "add",
            "this kind of archive cannot take files",
        ));
    }
    if archive
        .tree
        .get(request.into)
        .is_none_or(|n| n.kind != EntryKind::Dir)
    {
        return Err(AppError::io("add", "not a folder of the archive"));
    }
    if request.sources.is_empty() {
        return Err(AppError::io("sources", "nothing to add"));
    }
    archive.check_present()?;
    if (archive.content_encrypted || archive.names_hidden) && request.password.is_none() {
        return Err(AppError::PasswordRequired);
    }
    let itself = fs::canonicalize(&archive.path).map_err(|e| AppError::io("add", e))?;
    let mut names = HashSet::new();
    for source in request.sources {
        let unreadable = || AppError::SourcesUnreadable {
            names: vec![display_name(source)],
        };
        fs::symlink_metadata(source).map_err(|_| unreadable())?;
        let Some(name) = source.file_name() else {
            return Err(AppError::io("sources", "a source has no name"));
        };
        if !names.insert(name.to_owned()) {
            return Err(AppError::io(
                "sources",
                format!("two items are named “{}”", name.to_string_lossy()),
            ));
        }
        // an archive never holds itself, not even inside a folder
        if fs::canonicalize(source).is_ok_and(|s| itself.starts_with(s)) {
            return Err(AppError::io("sources", "the archive itself is among them"));
        }
    }
    Ok(())
}

/// One item to add, and the name it ends up with in the target folder.
struct Planned<'a> {
    source: &'a Path,
    name: &'a OsStr,
    to: Vec<u8>,
}

/// Adds the sources into `request.into`. `reporter` is asked about conflicts
/// and receives 7zz's progress (names, never paths).
pub async fn add(
    engine: &Engine,
    request: &Request<'_>,
    journal: &Journal,
    reporter: &mut impl Reporter,
    cancel: &CancellationToken,
) -> Result<Added> {
    check(request)?;
    let archive = request.archive;
    let tree = &archive.tree;
    let io = |e: io::Error| AppError::io("add", e);

    // 1. conflicts, settled before anything is written
    let folder_name = if request.into == NodeId::ROOT {
        archive.name.clone()
    } else {
        tree.node(request.into).name.to_string()
    };
    let mut taken: Vec<String> = tree
        .node(request.into)
        .children
        .iter()
        .map(|&id| tree.node(id).name.to_string())
        .collect();
    let mut planned = Vec::new();
    let mut replaced = Vec::new();
    let mut skipped = 0u32;
    let mut remembered = None;
    for source in request.sources {
        let name = source.file_name().expect("checked");
        let shown = name.to_string_lossy();
        let meta = fs::symlink_metadata(source).map_err(io)?;
        let existing = tree
            .node(request.into)
            .children
            .iter()
            .copied()
            .find(|&id| names::same(&tree.node(id).name, &shown));
        let mut to = name.as_bytes().to_vec();
        if let Some(existing) = existing {
            let choice = match remembered {
                Some(choice) => choice,
                None => {
                    let conflict = Conflict {
                        name: shown.to_string(),
                        folder: folder_name.clone(),
                        existing: node_info(tree, existing),
                        incoming: info(&meta),
                        replaces_folders: true,
                    };
                    let answer = reporter
                        .conflict(conflict)
                        .await
                        .ok_or(AppError::Cancelled)?;
                    if answer.apply_to_all {
                        remembered = Some(answer.choice);
                    }
                    answer.choice
                }
            };
            match choice {
                ConflictChoice::Replace => replaced.push(existing),
                ConflictChoice::KeepBoth => {
                    to = (2u32..)
                        .map(|n| numbered(name.as_bytes(), meta.is_dir(), n))
                        .find(|candidate| {
                            let candidate = String::from_utf8_lossy(candidate);
                            !taken.iter().any(|t| names::same(t, &candidate))
                        })
                        .expect("a free name exists");
                }
                ConflictChoice::Skip => {
                    skipped += 1;
                    continue;
                }
            }
        }
        taken.push(String::from_utf8_lossy(&to).into_owned());
        planned.push(Planned { source, name, to });
    }
    if planned.is_empty() {
        return Ok(Added { added: 0, skipped });
    }
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }

    // 2. a copy, next to the archive: the only file 7zz changes. Checked once
    // more: a conflict may have waited a long time for its answer
    archive.check_present()?;
    let folder = archive
        .path
        .parent()
        .ok_or_else(|| io(io::ErrorKind::NotFound.into()))?;
    let staging = Staging::create(folder, journal).map_err(io)?;
    let file_name = archive.path.file_name().expect("an archive has a name");
    let work = staging.path().join(file_name);
    fs::copy(&archive.path, &work).map_err(io)?;
    let common = |args: &[&str]| -> Vec<OsString> {
        let mut all: Vec<OsString> = args.iter().map(OsString::from).collect();
        all.extend(["-bso0", "-bse2", "-spd", "-scsUTF-8"].map(OsString::from));
        if request.password.is_some() {
            all.push("-p".into());
        }
        all
    };
    let options = || RunOptions {
        password: request.password,
        // a 7z whose names are hidden asks for it to be read, then to be rewritten
        password_lines: 2,
        cancel: Some(cancel),
        ..RunOptions::default()
    };

    // 2.1 what is replaced goes first
    if !replaced.is_empty() {
        let list = engine.list_file(
            replaced
                .iter()
                .map(|&id| tree.raw_path(id))
                .collect::<Vec<_>>()
                .iter()
                .map(Vec::as_slice),
        )?;
        let mut args = common(&["d", "-bsp0"]);
        args.push(work.clone().into());
        args.push(list.include_arg());
        succeed(engine.run(&args, options()).await?)?;
    }

    // 2.2 root items named like an incoming one step aside
    let incoming: Vec<String> = planned
        .iter()
        .map(|p| p.name.to_string_lossy().into_owned())
        .collect();
    let parked: Vec<(Vec<u8>, Vec<u8>)> = tree
        .node(NodeId::ROOT)
        .children
        .iter()
        .copied()
        .filter(|id| !replaced.contains(id))
        .filter(|&id| incoming.iter().any(|n| names::same(&tree.node(id).name, n)))
        .enumerate()
        .map(|(i, id)| {
            let aside = format!(".furozip-aside-{}-{i}", std::process::id()).into_bytes();
            (tree.raw_path(id), aside)
        })
        .collect();
    if !parked.is_empty() {
        rename(
            engine,
            &work,
            parked
                .iter()
                .map(|(from, to)| (from.as_slice(), to.as_slice())),
            &common,
            options(),
        )
        .await?;
    }

    // 2.3 added at the root, from their own folders
    let mut by_folder: BTreeMap<&Path, Vec<&Planned>> = BTreeMap::new();
    for item in &planned {
        let parent = item.source.parent().unwrap_or(Path::new("/"));
        by_folder.entry(parent).or_default().push(item);
    }
    for (parent, items) in by_folder {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        let list = engine.list_file(items.iter().map(|i| i.name.as_bytes()))?;
        let mut args = common(&["a", "-bsp1", "-snl", "-ssp"]);
        match archive.format.as_str() {
            "zip" if request.password.is_some() => args.push("-mem=AES256".into()),
            "7z" if archive.names_hidden => args.push("-mhe=on".into()),
            _ => {}
        }
        if archive.format == "zip" {
            args.push("-mcu=on".into());
        }
        // the copy being written is never part of itself
        if let Some(own) = staging.path().file_name() {
            let mut exclude = OsString::from("-xr!");
            exclude.push(own);
            args.push(exclude);
        }
        let sources: Vec<PathBuf> = items.iter().map(|i| i.source.to_owned()).collect();
        let _apple_double = if request.exclude_mac {
            mac_exclusions(engine, &sources, cancel, &mut args)?
        } else {
            None
        };
        args.push(work.clone().into());
        args.push(list.include_arg());
        let mut on_progress = |mut p: Progress| {
            p.current = p.current.as_deref().map(|c| display_name(Path::new(c)));
            reporter.progress(p);
        };
        let output = engine
            .run(
                &args,
                RunOptions {
                    progress: Some(&mut on_progress),
                    cwd: Some(parent),
                    ..options()
                },
            )
            .await?;
        if let Status::Warning(_) = output.status {
            return Err(AppError::SourcesUnreadable {
                names: unreadable(&output.stderr, ""),
            });
        }
        succeed(output)?;
    }

    // 2.4 into the target folder, under their final names; the others come back
    let into = if request.into == NodeId::ROOT {
        Vec::new()
    } else {
        let mut path = tree.raw_path(request.into);
        path.push(b'/');
        path
    };
    let mut moves: Vec<(Vec<u8>, Vec<u8>)> = planned
        .iter()
        .map(|p| {
            (
                p.name.as_bytes().to_vec(),
                [into.as_slice(), &p.to].concat(),
            )
        })
        .filter(|(from, to)| from != to)
        .collect();
    moves.extend(parked.into_iter().map(|(from, aside)| (aside, from)));
    if !moves.is_empty() {
        rename(
            engine,
            &work,
            moves
                .iter()
                .map(|(from, to)| (from.as_slice(), to.as_slice())),
            &common,
            options(),
        )
        .await?;
    }

    // 3. in place, at once
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }
    fs::rename(&work, &archive.path).map_err(io)?;
    drop(staging);
    Ok(Added {
        added: planned.len() as u32,
        skipped,
    })
}

/// `rn` with old and new names paired in a list file: a name may start with
/// a dash, or hold `*`.
async fn rename<'p>(
    engine: &Engine,
    work: &Path,
    pairs: impl Iterator<Item = (&'p [u8], &'p [u8])>,
    common: &(dyn Fn(&[&str]) -> Vec<OsString> + Sync),
    options: RunOptions<'_>,
) -> Result<()> {
    let lines: Vec<&[u8]> = pairs.flat_map(|(from, to)| [from, to]).collect();
    let list = engine.list_file(lines)?;
    let mut args = common(&["rn", "-bsp0"]);
    args.push(work.into());
    args.push(list.include_arg());
    succeed(engine.run(&args, options).await?)
}

fn succeed(output: crate::engine::Output) -> Result<()> {
    match output.status {
        Status::Ok => Ok(()),
        Status::Failed(error) => Err(error),
        Status::NeedsPassword => Err(AppError::WrongPasswordOrCorrupt),
        Status::Warning(_) => Err(AppError::Engine {
            code: output.code,
            detail: output.stderr.lines().last().unwrap_or_default().to_owned(),
        }),
    }
}

/// An entry of the archive, described as the conflict dialog shows it.
fn node_info(tree: &Tree, id: NodeId) -> ItemInfo {
    let node = tree.node(id);
    ItemInfo {
        kind: match node.kind {
            EntryKind::Dir => RowKind::Dir,
            EntryKind::Symlink => RowKind::Link,
            _ => RowKind::File,
        },
        size: (node.kind != EntryKind::Dir).then_some(node.size).flatten(),
        modified: node.modified,
    }
}
