//! Extraction, the only operation that writes outside the private folder.
//!
//! 1. Refuse archives the listing already found hostile ([`safety::precheck`]).
//! 2. Compare the announced size with the free space of the destination.
//! 3. Let 7zz write into a [`Staging`] folder inside the destination.
//! 4. Tidy the staging folder: legacy names decoded, folder permissions made
//!    usable, set-id bits dropped.
//! 5. Check it again ([`safety::verify_staging`]): no link may lead outside.
//! 6. Leave out the files only macOS uses, unless they are shown
//!    ([`MacFiles`]); copy the archive's quarantine attribute to everything
//!    (macOS).
//! 7. Move the result into place, folder by folder, asking about conflicts.
//!
//! Cancelling at any point kills 7zz, waits for it, then deletes the staging
//! folder: no partial file is ever left in the destination.
//!
//! Where things land:
//! - [`Selection::All`]: into the destination, or into a folder named after the
//!   archive when it holds several items at its root;
//! - [`Selection::Entries`]: into the destination, with paths relative to the
//!   folder being displayed (`base`), as 7-Zip does.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::future::Future;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::archive::{Access, Archive};
use crate::engine::{CancellationToken, Engine, Progress, RunOptions, Status};
use crate::error::{AppError, Result};
use crate::listing::EntryKind;
use crate::names;
use crate::safety;
use crate::secret::Password;
use crate::staging::{Journal, Staging};
use crate::tree::{MacFiles, NodeId, RowKind, Tree};

pub enum Selection {
    All,
    /// Entries under `base` (the folder on screen, or the one searched).
    Entries {
        base: NodeId,
        nodes: Vec<NodeId>,
    },
}

pub struct Request<'a> {
    pub archive: &'a Archive,
    pub selection: Selection,
    pub destination: &'a Path,
    pub password: Option<&'a Password>,
    /// Hidden: `.DS_Store`, `._name` and `__MACOSX` are left behind, as the
    /// list leaves them out.
    pub mac_files: MacFiles,
}

#[derive(Debug)]
pub struct Extracted {
    /// Files and links written (folders not counted).
    pub written: u32,
    pub skipped: u32,
    /// The items written at the top level, to select in the Finder.
    pub top_level: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ConflictChoice {
    /// Not offered for an existing folder: a folder is never replaced by a file.
    Replace,
    /// The incoming item gets a free name, as in the Finder: `name 2.ext`.
    KeepBoth,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    pub choice: ConflictChoice,
    /// Use the same answer for every later conflict of this extraction.
    pub apply_to_all: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ItemInfo {
    pub kind: RowKind,
    pub size: Option<u64>,
    /// Seconds since the epoch: a real instant, unlike archive dates.
    pub modified: Option<i64>,
}

/// An item of the same name already exists where an extracted (or added)
/// item goes. Extracting, folders merge without asking and this is asked file
/// by file; adding, it is asked for each item added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub name: String,
    /// Name of the folder that holds both.
    pub folder: String,
    pub existing: ItemInfo,
    pub incoming: ItemInfo,
    /// « Replace » replaces an existing folder whole (adding to an archive,
    /// as the Finder does), rather than being withheld from it (extracting).
    pub replaces_folders: bool,
}

/// How an extraction talks to whoever started it.
pub trait Reporter: Send {
    fn progress(&mut self, progress: Progress);
    /// `None` stops the extraction, like a cancellation.
    fn conflict(&mut self, conflict: Conflict) -> impl Future<Output = Option<Resolution>> + Send;
}

pub async fn extract(
    engine: &Engine,
    request: Request<'_>,
    journal: &Journal,
    reporter: &mut impl Reporter,
    cancel: &CancellationToken,
) -> Result<Extracted> {
    let archive = request.archive;
    let tree = &archive.tree;
    if !archive.unsafe_entries.is_empty() {
        return Err(AppError::UnsafeEntries {
            entries: archive.unsafe_entries.clone(),
        });
    }
    archive.check_unchanged()?;
    let dest =
        std::path::absolute(request.destination).map_err(|e| AppError::io("destination", e))?;
    let meta = fs::metadata(&dest).map_err(|e| AppError::io("destination", e))?;
    if !meta.is_dir() {
        return Err(AppError::io("destination", "not a folder"));
    }

    let (base, nodes) = match &request.selection {
        Selection::All => (NodeId::ROOT, Vec::new()),
        Selection::Entries { base, nodes } => {
            let nodes = top_level(tree, *base, nodes);
            if nodes.is_empty() {
                return Err(AppError::io("extract", "nothing selected"));
            }
            (*base, nodes)
        }
    };
    // asked before anything is written, rather than read from a failing 7zz
    if request.password.is_none() && needs_password(archive, &request.selection) {
        return Err(AppError::PasswordRequired);
    }

    let needed: u64 = if nodes.is_empty() {
        tree.node(NodeId::ROOT).size.unwrap_or(0)
    } else {
        nodes
            .iter()
            .map(|id| tree.node(*id).size.unwrap_or(0))
            .sum()
    };
    let available = available_space(&dest)?;
    if needed > available {
        return Err(AppError::NotEnoughSpace { needed, available });
    }

    let staging = Staging::create(&dest, journal).map_err(|e| AppError::io("staging folder", e))?;
    run_7zz(
        engine,
        archive,
        &nodes,
        staging.path(),
        request.password,
        reporter,
        cancel,
    )
    .await?;

    let source = if base == NodeId::ROOT {
        staging.path().to_path_buf()
    } else {
        staging.path().join(tree.display_path(NodeId::ROOT, base))
    };
    let quarantine = quarantine_of(&archive.path);
    let total = prepare(
        staging.path(),
        &source,
        quarantine.as_deref(),
        request.mac_files,
    )?;
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }

    let several_at_root = tree.shown_children(NodeId::ROOT, request.mac_files).count() > 1;
    if matches!(request.selection, Selection::All) && several_at_root {
        let (folder, created) =
            folder_for(&dest, &archive.name).map_err(|e| AppError::io("create folder", e))?;
        let merged = merge(&source, &folder, reporter, cancel).await;
        if created && merged.is_err() {
            let _ = fs::remove_dir(&folder); // only if still empty
        }
        let (skipped, _) = merged?;
        return Ok(Extracted {
            written: total - skipped.min(total),
            skipped,
            top_level: vec![folder],
        });
    }
    let (skipped, top_level) = merge(&source, &dest, reporter, cancel).await?;
    Ok(Extracted {
        written: total - skipped.min(total),
        skipped,
        top_level,
    })
    // `staging` dropped here: whatever was skipped goes with it
}

/// Whether extracting `selection` reads encrypted data. A selection of plain
/// files from a partly encrypted archive needs no password.
pub fn needs_password(archive: &Archive, selection: &Selection) -> bool {
    if archive.names_hidden {
        return true;
    }
    if !archive.content_encrypted {
        return false;
    }
    match selection {
        Selection::All => true,
        Selection::Entries { base, nodes } => top_level(&archive.tree, *base, nodes)
            .into_iter()
            .flat_map(|id| archive.tree.subtree(id))
            .any(|id| archive.tree.node(id).encrypted),
    }
}

/// What a selection writes at the top of the destination: for each selected
/// node, the child of `base` it lies in (itself, in a folder's own list; the
/// first folder of its path, among search results). Each once, in tree order.
pub fn landing(tree: &Tree, selection: &Selection) -> Vec<NodeId> {
    let (base, nodes) = match selection {
        Selection::All => {
            return tree.node(NodeId::ROOT).children.clone();
        }
        Selection::Entries { base, nodes } => (*base, nodes),
    };
    let mut landing: Vec<NodeId> = top_level(tree, base, nodes)
        .into_iter()
        .map(|mut id| {
            while tree.node(id).parent != base {
                id = tree.node(id).parent;
            }
            id
        })
        .collect();
    landing.sort();
    landing.dedup();
    landing
}

/// The selected nodes that lie under `base`, without those already brought in
/// by a selected ancestor (a search can list a folder and its content).
pub(crate) fn top_level(tree: &Tree, base: NodeId, nodes: &[NodeId]) -> Vec<NodeId> {
    let chosen: HashSet<NodeId> = nodes.iter().copied().collect();
    let mut kept: Vec<NodeId> = chosen
        .iter()
        .copied()
        .filter(|&id| {
            if id == NodeId::ROOT || tree.get(id).is_none() {
                return false;
            }
            let mut under_base = base == NodeId::ROOT;
            let mut cur = tree.node(id).parent;
            loop {
                if cur == base {
                    under_base = true;
                }
                if chosen.contains(&cur) {
                    return false;
                }
                if cur == NodeId::ROOT {
                    return under_base;
                }
                cur = tree.node(cur).parent;
            }
        })
        .collect();
    kept.sort();
    kept
}

async fn run_7zz(
    engine: &Engine,
    archive: &Archive,
    nodes: &[NodeId],
    out: &Path,
    password: Option<&Password>,
    reporter: &mut impl Reporter,
    cancel: &CancellationToken,
) -> Result<()> {
    let tree = &archive.tree;
    let piped = archive.access == Access::Piped;
    // -bso1: keeps "Enter password" visible to the diagnosis (only a short summary otherwise)
    let mut args: Vec<OsString> = ["x", "-bso1", "-bse2", "-bsp1", "-aou", "-spd"]
        .into_iter()
        .map(OsString::from)
        .collect();
    let mut out_arg = OsString::from("-o");
    out_arg.push(out);
    args.push(out_arg);
    // 7zz refuses any link target with a `..`, even one that stays inside the
    // archive (docs/engine.md, row 29). When every target is known, the
    // pre-check has already refused those leaving it, and the staging check
    // runs again after extraction: 7zz's blunter rule can be lifted. Unknown
    // targets (encrypted links) keep it.
    let targets_known = tree
        .ids()
        .all(|id| tree.node(id).kind != EntryKind::Symlink || tree.node(id).link.is_some());
    if targets_known {
        args.push("-snld20".into());
    }
    if piped {
        args.extend(["-si".into(), "-ttar".into()]);
    }

    // Entry names travel in list files, never in argv (an entry may be called
    // "-y"). The files live until 7zz has run.
    let mut lists = Vec::new();
    let mut include_arg = None;
    if !nodes.is_empty() {
        args.push("-scsUTF-8".into());
        // a selected file must not bring along a folder of the same name
        let below: Vec<Vec<u8>> = nodes
            .iter()
            .filter(|id| tree.node(**id).kind != EntryKind::Dir)
            .map(|id| [tree.raw_path(*id).as_slice(), b"/"].concat())
            .collect();
        if !below.is_empty() {
            let exclude = engine.list_file(below.iter().map(Vec::as_slice))?;
            args.push(exclude.exclude_arg());
            lists.push(exclude);
        }
        let names: Vec<Vec<u8>> = nodes.iter().map(|id| tree.raw_path(*id)).collect();
        let include = engine.list_file(names.iter().map(Vec::as_slice))?;
        include_arg = Some(include.include_arg());
        lists.push(include);
    }
    if !piped {
        args.push(archive.path.clone().into());
    }
    args.extend(include_arg);

    let mut on_progress = |p: Progress| reporter.progress(p);
    let out = engine
        .run(
            &args,
            RunOptions {
                password: if piped { None } else { password },
                piped_from: piped.then_some(archive.path.as_path()),
                progress: Some(&mut on_progress),
                cancel: Some(cancel),
                ..RunOptions::default()
            },
        )
        .await?;
    drop(lists);
    match out.status {
        Status::Ok | Status::Warning(_) => Ok(()),
        Status::NeedsPassword if password.is_none() => Err(AppError::PasswordRequired),
        Status::NeedsPassword => Err(AppError::WrongPasswordOrCorrupt),
        Status::Failed(e) => Err(e),
    }
}

/// Steps 4 to 6 on the staging folder. Returns the number of files and links
/// under `source`.
fn prepare(staging: &Path, source: &Path, quarantine: Option<&[u8]>, mac: MacFiles) -> Result<u32> {
    let io = |e: io::Error| AppError::io("check extracted files", e);
    tidy(staging).map_err(io)?;
    if fs::symlink_metadata(source).is_err() {
        return Ok(0); // 7zz wrote nothing (empty selection after all)
    }
    let found = safety::verify_staging(source).map_err(io)?;
    if !found.is_empty() {
        return Err(AppError::UnsafeEntries { entries: found });
    }
    let mut files = 0u32;
    let mut stack = vec![source.to_path_buf()];
    if let Some(value) = quarantine {
        set_quarantine(source, value).map_err(io)?;
    }
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(io)? {
            let entry = entry.map_err(io)?;
            let kind = entry.file_type().map_err(io)?;
            // names are decoded by now, as the list shows them
            if mac == MacFiles::Hide
                && names::is_mac_extra(&entry.file_name().to_string_lossy(), kind.is_dir())
            {
                if kind.is_dir() {
                    fs::remove_dir_all(entry.path()).map_err(io)?;
                } else {
                    fs::remove_file(entry.path()).map_err(io)?;
                }
                continue;
            }
            if kind.is_dir() {
                stack.push(entry.path());
            } else {
                files = files.saturating_add(1);
            }
            if let Some(value) = quarantine
                && !kind.is_symlink()
            {
                set_quarantine(&entry.path(), value).map_err(io)?;
            }
        }
    }
    Ok(files)
}

/// Decodes legacy names (docs/engine.md, row 21), gives the owner full access
/// to every folder (a tar may store folders nobody can enter, which would also
/// block the clean-up) and drops set-user-id, set-group-id and sticky bits.
fn tidy(root: &Path) -> io::Result<()> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let mut path = entry.path();
            let (shown, legacy) = names::display(entry.file_name().as_bytes());
            if legacy {
                let renamed = dir.join(&shown);
                // two legacy names may decode to the same text: keep the second as listed
                if renamed != path && fs::symlink_metadata(&renamed).is_err() {
                    fs::rename(&path, &renamed)?;
                    path = renamed;
                }
            }
            let meta = fs::symlink_metadata(&path)?;
            let mode = meta.permissions().mode();
            if meta.is_dir() {
                fs::set_permissions(&path, fs::Permissions::from_mode((mode & 0o777) | 0o700))?;
                stack.push(path);
            } else if meta.is_file() && mode & 0o7000 != 0 {
                fs::set_permissions(&path, fs::Permissions::from_mode(mode & 0o777))?;
            }
        }
    }
    Ok(())
}

/// Moves everything inside `source` into `target`. Folders merge; for any
/// other clash the reporter is asked. Returns the number of files skipped and
/// the final paths of the top-level items.
async fn merge(
    source: &Path,
    target: &Path,
    reporter: &mut impl Reporter,
    cancel: &CancellationToken,
) -> Result<(u32, Vec<PathBuf>)> {
    let io = |e: io::Error| AppError::io("move extracted files", e);
    let mut skipped = 0u32;
    let mut remembered: Option<ConflictChoice> = None;
    let mut top_level = Vec::new();
    if fs::symlink_metadata(source).is_err() {
        return Ok((0, top_level));
    }
    let mut stack = vec![(source.to_path_buf(), target.to_path_buf(), true)];
    while let Some((from_dir, to_dir, top)) = stack.pop() {
        let mut entries = fs::read_dir(&from_dir)
            .and_then(|it| it.collect::<io::Result<Vec<_>>>())
            .map_err(io)?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if cancel.is_cancelled() {
                return Err(AppError::Cancelled);
            }
            let name = entry.file_name();
            let from = entry.path();
            let to = to_dir.join(&name);
            let incoming = fs::symlink_metadata(&from).map_err(io)?;
            let placed = match fs::symlink_metadata(&to) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    fs::rename(&from, &to).map_err(io)?;
                    Some(to)
                }
                Err(e) => return Err(io(e)),
                Ok(existing) if existing.is_dir() && incoming.is_dir() => {
                    stack.push((from, to.clone(), false));
                    Some(to)
                }
                Ok(existing) => {
                    let choice = match remembered {
                        Some(choice) => choice,
                        None => {
                            let conflict = Conflict {
                                name: name.to_string_lossy().into_owned(),
                                folder: to_dir
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                                existing: info(&existing),
                                incoming: info(&incoming),
                                replaces_folders: false,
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
                    if cancel.is_cancelled() {
                        return Err(AppError::Cancelled);
                    }
                    let choice = match choice {
                        ConflictChoice::Replace if existing.is_dir() => ConflictChoice::KeepBoth,
                        other => other,
                    };
                    match choice {
                        ConflictChoice::Skip => {
                            skipped = skipped.saturating_add(count_files(&from).map_err(io)?);
                            None
                        }
                        ConflictChoice::KeepBoth => {
                            let free = free_name(&to_dir, &name, incoming.is_dir()).map_err(io)?;
                            fs::rename(&from, &free).map_err(io)?;
                            Some(free)
                        }
                        ConflictChoice::Replace => {
                            // `existing` is a file or a link here: rename replaces it
                            // atomically, except by a folder
                            if incoming.is_dir() {
                                fs::remove_file(&to).map_err(io)?;
                            }
                            fs::rename(&from, &to).map_err(io)?;
                            Some(to)
                        }
                    }
                }
            };
            if top && let Some(path) = placed {
                top_level.push(path);
            }
        }
    }
    Ok((skipped, top_level))
}

pub(crate) fn info(meta: &fs::Metadata) -> ItemInfo {
    let kind = if meta.is_dir() {
        RowKind::Dir
    } else if meta.is_symlink() {
        RowKind::Link
    } else {
        RowKind::File
    };
    ItemInfo {
        kind,
        size: meta.is_file().then_some(meta.len()),
        modified: meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_secs()).ok()),
    }
}

fn count_files(path: &Path) -> io::Result<u32> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Ok(1);
    }
    let mut total = 0u32;
    for entry in fs::read_dir(path)? {
        total = total.saturating_add(count_files(&entry?.path())?);
    }
    Ok(total)
}

/// "name 2.ext", "name 3.ext"… (the extension is kept for files only, and a
/// leading dot is not an extension).
pub fn free_name(dir: &Path, name: &OsStr, is_dir: bool) -> io::Result<PathBuf> {
    for n in 2u32.. {
        let path = dir.join(OsStr::from_bytes(&numbered(name.as_bytes(), is_dir, n)));
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(path),
            Err(e) => return Err(e),
            Ok(_) => {}
        }
    }
    unreachable!("a free name exists")
}

/// `name n`, before a file's extension: « photo 2.jpg », « Photos 2 ».
pub(crate) fn numbered(name: &[u8], is_dir: bool, n: u32) -> Vec<u8> {
    let split = if is_dir {
        None
    } else {
        name.iter().rposition(|b| *b == b'.').filter(|at| *at > 0)
    };
    let (stem, ext) = match split {
        Some(at) => name.split_at(at),
        None => (name, &b""[..]),
    };
    let mut candidate = stem.to_vec();
    candidate.extend_from_slice(format!(" {n}").as_bytes());
    candidate.extend_from_slice(ext);
    candidate
}

/// "Photos.tar.gz" → "Photos": the folder that receives an archive with several
/// items at its root.
pub fn folder_name(archive_name: &str) -> String {
    let mut stem = match archive_name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => archive_name,
    };
    if stem.len() > 4 && stem.to_ascii_lowercase().ends_with(".tar") {
        stem = &stem[..stem.len() - 4];
    }
    match stem {
        "" | "." | ".." => archive_name.to_owned(),
        stem => stem.to_owned(),
    }
}

/// The folder named after the archive: reused if it exists, renamed if the
/// name is taken by a file. Also says whether it was created here.
fn folder_for(dest: &Path, archive_name: &str) -> io::Result<(PathBuf, bool)> {
    let name = folder_name(archive_name);
    let mut folder = dest.join(&name);
    match fs::symlink_metadata(&folder) {
        Ok(meta) if meta.is_dir() => return Ok((folder, false)),
        Ok(_) => folder = free_name(dest, OsStr::new(&name), true)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    fs::create_dir(&folder)?;
    Ok((folder, true))
}

fn available_space(dir: &Path) -> Result<u64> {
    let stats = rustix::fs::statvfs(dir).map_err(|e| AppError::io("free space", e))?;
    Ok(stats.f_bavail.saturating_mul(stats.f_frsize))
}

#[cfg(target_os = "macos")]
const QUARANTINE: &str = "com.apple.quarantine";

/// The archive's quarantine attribute, set by the browser or mail app that
/// downloaded it. Copied to every extracted item so Gatekeeper still checks them.
#[cfg(target_os = "macos")]
pub(crate) fn quarantine_of(archive: &Path) -> Option<Vec<u8>> {
    let size = rustix::fs::getxattr_query(archive, QUARANTINE).ok()?;
    let mut value = vec![0u8; size];
    let read = rustix::fs::getxattr(archive, QUARANTINE, &mut value[..]).ok()?;
    value.truncate(read);
    Some(value)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn quarantine_of(_archive: &Path) -> Option<Vec<u8>> {
    None
}

#[cfg(target_os = "macos")]
pub(crate) fn set_quarantine(path: &Path, value: &[u8]) -> io::Result<()> {
    match rustix::fs::setxattr(path, QUARANTINE, value, rustix::fs::XattrFlags::empty()) {
        // a volume without extended attributes: nothing to carry
        Err(rustix::io::Errno::NOTSUP) | Ok(()) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn set_quarantine(_path: &Path, _value: &[u8]) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names() {
        assert_eq!(folder_name("Photos.zip"), "Photos");
        assert_eq!(folder_name("Backup.tar.gz"), "Backup");
        assert_eq!(folder_name("Backup.TGZ"), "Backup");
        assert_eq!(folder_name("site.tar"), "site");
        assert_eq!(folder_name("v1.2.7z"), "v1.2");
        assert_eq!(folder_name("noext"), "noext");
        assert_eq!(folder_name(".zip"), ".zip");
        assert_eq!(folder_name("..zip"), "..zip");
        assert_eq!(folder_name(".tar.gz"), ".tar");
    }

    #[test]
    fn free_names_like_the_finder() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let name = |p: PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(
            name(free_name(d, OsStr::new("a.txt"), false).unwrap()),
            "a 2.txt"
        );
        fs::write(d.join("a 2.txt"), "").unwrap();
        assert_eq!(
            name(free_name(d, OsStr::new("a.txt"), false).unwrap()),
            "a 3.txt"
        );
        assert_eq!(
            name(free_name(d, OsStr::new(".env"), false).unwrap()),
            ".env 2"
        );
        assert_eq!(
            name(free_name(d, OsStr::new("v1.2"), true).unwrap()),
            "v1.2 2"
        );
        assert_eq!(
            name(free_name(d, OsStr::new("x.tar.gz"), false).unwrap()),
            "x.tar 2.gz"
        );
    }
}
