//! Adding files and folders to an archive, into one of its folders.
//!
//! 7zz adds only at an archive's root, each item under its own name, so:
//!
//! 1. Conflicts are settled first, item by item, as in the Finder: replace
//!    (a folder too, whole), keep both (`name 2`), or skip.
//! 2. On a copy ([`Rewrite`]):
//!    1. `d`: what is replaced is deleted;
//!    2. `rn`: root items named like an incoming item step aside;
//!    3. `a`: the items are added at the root, run from their own folder;
//!    4. `rn`: they move into the target folder under their final names, and
//!       what stepped aside comes back.
//! 3. The copy is checked, then takes the archive's place.
//!
//! Docs: engine.md (« Adding »).

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::archive::Archive;
use crate::create::{display_name, mac_exclusions, unreadable};
use crate::engine::{CancellationToken, Engine, Progress, Status};
use crate::error::{AppError, Result};
use crate::extract::{ConflictChoice, Reporter, info};
use crate::listing::EntryKind;
use crate::names;
use crate::rewrite::{Arrivals, Pair, Rewrite, join, succeed, temporary};
pub use crate::rewrite::{Updated, updatable};
use crate::secret::Password;
use crate::staging::Journal;
use crate::tree::NodeId;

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
    /// The answer to every conflict, known beforehand: a copy pasted next to
    /// its original is kept beside it. `None`: ask.
    pub on_conflict: Option<ConflictChoice>,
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
    archive.check_unchanged()?;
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

/// One item to add, and where it ends up.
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
) -> Result<Updated> {
    check(request)?;
    let archive = request.archive;
    let tree = &archive.tree;

    // 1. conflicts, settled before anything is written
    let folder = tree.path(request.into);
    let mut arrivals = Arrivals::new(archive, request.into, request.on_conflict);
    let mut planned = Vec::new();
    for source in request.sources {
        let name = source.file_name().expect("checked");
        let meta = fs::symlink_metadata(source).map_err(|e| AppError::io("add", e))?;
        let shown = name.to_string_lossy();
        // left out below, wherever it is: neither asked about nor counted
        if request.exclude_mac && names::is_mac_extra(&shown, meta.is_dir()) {
            continue;
        }
        let settled = arrivals
            .settle(name.as_bytes(), &shown, info(&meta), reporter)
            .await?;
        if let Some(to) = settled {
            let to = join(&folder, &to);
            planned.push(Planned { source, name, to });
        }
    }
    let Arrivals {
        replaced, skipped, ..
    } = arrivals;
    if planned.is_empty() {
        return Ok(Updated::nothing(skipped));
    }

    // 2. on a copy, next to the archive
    let work = Rewrite::begin(engine, archive, request.password, journal, cancel).await?;

    // 2.1 what is replaced goes first
    let gone: Vec<Vec<u8>> = replaced.iter().map(|&id| work.path_of(id)).collect();
    work.delete(&gone, None).await?;

    // 2.2 root items named like an incoming one step aside
    let incoming: Vec<_> = planned.iter().map(|p| p.name.to_string_lossy()).collect();
    let parked: Vec<Pair> = tree
        .node(NodeId::ROOT)
        .children
        .iter()
        .copied()
        .filter(|id| !replaced.contains(id))
        .filter(|&id| incoming.iter().any(|n| names::same(&tree.node(id).name, n)))
        .enumerate()
        .map(|(i, id)| (work.path_of(id), temporary("aside", i)))
        .collect();
    work.rename(&parked, None).await?;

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
        let sources: Vec<PathBuf> = items.iter().map(|i| i.source.to_owned()).collect();
        let mut extra = Vec::new();
        let _apple_double = if request.exclude_mac {
            mac_exclusions(engine, &sources, cancel, &mut extra)?
        } else {
            None
        };
        let mut on_progress = |mut p: Progress| {
            p.current = p.current.as_deref().map(|c| display_name(Path::new(c)));
            reporter.progress(p);
        };
        let names: Vec<&OsStr> = items.iter().map(|i| i.name).collect();
        let output = work
            .add(parent, &names, extra, Some(&mut on_progress))
            .await?;
        if let Status::Warning(_) = output.status {
            return Err(AppError::SourcesUnreadable {
                names: unreadable(&output.stderr, ""),
            });
        }
        succeed(output)?;
    }

    // 2.4 into the target folder, under their final names; the others come back
    let mut moves: Vec<Pair> = planned
        .iter()
        .flat_map(|p| {
            // a name on a Mac's disk may be stored decomposed, or not
            let name = p.name.to_string_lossy();
            let forms = [
                p.name.as_bytes().to_vec(),
                name.nfc().collect::<String>().into_bytes(),
                name.nfd().collect::<String>().into_bytes(),
            ];
            forms.map(|from| (from, p.to.clone()))
        })
        .collect();
    moves.dedup();
    moves.extend(parked.into_iter().map(|(from, aside)| (aside, from)));
    work.rename(&moves, None).await?;

    // 3. checked, then in place at once
    let items: Vec<Vec<u8>> = planned.into_iter().map(|p| p.to).collect();
    let fresh = work.commit(&[], &items).await?;
    Ok(Updated {
        archive: Some(fresh),
        count: items.len() as u32,
        skipped,
        items,
        moved: Vec::new(),
    })
}
