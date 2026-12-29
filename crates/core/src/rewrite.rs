//! Changing an archive safely: everything that writes into an existing one
//! ([`crate::update`] adds, [`crate::edit`] deletes, renames and moves) goes
//! through a [`Rewrite`].
//!
//! 1. The archive is copied into a [`Staging`] folder next to it (a clone on
//!    APFS). 7zz changes the copy, never the archive.
//! 2. The copy is read back and compared with what was asked: 7zz answers
//!    « OK » to a deletion that matched nothing.
//! 3. It takes the archive's permissions and extended attributes (a
//!    downloaded archive stays in quarantine), then its place, with a rename.
//!
//! Whatever fails or is cancelled, the staging folder goes and the archive
//! stays as it was. Docs: engine.md (« Editing »).

use std::collections::{BTreeSet, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use crate::archive::{Access, Archive, Opened};
use crate::engine::{CancellationToken, Engine, ListFile, Output, Progress, RunOptions, Status};
use crate::error::{AppError, Result};
use crate::extract::{Conflict, ConflictChoice, ItemInfo, Reporter, numbered};
use crate::extract::{quarantine_of, set_quarantine};
use crate::listing::EntryKind;
use crate::names;
use crate::secret::Password;
use crate::staging::{Journal, Staging};
use crate::tar_headers::{self, Headers};
use crate::tree::{NodeId, RowKind, Tree, path_key};

/// Formats 7zz writes in place. A compressed tarball would be rewritten
/// whole; RAR, ISO, DMG and the others are read-only for 7zz.
const UPDATABLE: [&str; 3] = ["zip", "7z", "tar"];

/// Whether `archive` can be changed. Not one 7zz read with a warning
/// (damaged, truncated): rewriting it could lose what it still holds.
pub fn updatable(archive: &Archive) -> bool {
    archive.access == Access::Direct
        && UPDATABLE.contains(&archive.format.as_str())
        && archive.warning.is_none()
        && archive.headers != Headers::Damaged
}

/// How a change ended.
pub struct Updated {
    /// The archive, read again. `None`: nothing changed, everything skipped.
    pub archive: Option<Box<Archive>>,
    /// Items added, deleted, moved… (a folder counts as one).
    pub count: u32,
    pub skipped: u32,
    /// Where the items are now, as [`Tree::path`] writes it: to select them.
    pub items: Vec<Vec<u8>>,
    /// What moved, from and to: [`Updated::follow`].
    pub moved: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Updated {
    pub(crate) fn nothing(skipped: u32) -> Self {
        Updated {
            archive: None,
            count: 0,
            skipped,
            items: Vec::new(),
            moved: Vec::new(),
        }
    }

    /// Where what was at `path` is now, itself or a folder above it moved.
    pub fn follow(&self, path: &[u8]) -> Vec<u8> {
        self.moved
            .iter()
            .find_map(|(from, to)| {
                let rest = path.strip_prefix(from.as_slice())?;
                (rest.is_empty() || rest[0] == b'/').then(|| [to, rest].concat())
            })
            .unwrap_or_else(|| path.to_vec())
    }
}

type OnProgress<'p> = Option<&'p mut (dyn FnMut(Progress) + Send)>;

/// Old and new path of an entry, as 7zz takes them.
pub(crate) type Pair = (Vec<u8>, Vec<u8>);

/// A change in progress: the only copy 7zz writes to.
pub(crate) struct Rewrite<'a> {
    engine: &'a Engine,
    archive: &'a Archive,
    password: Option<&'a Password>,
    cancel: &'a CancellationToken,
    staging: Staging<'a>,
    copy: PathBuf,
}

fn io_error(e: io::Error) -> AppError {
    AppError::io("change archive", e)
}

impl<'a> Rewrite<'a> {
    pub async fn begin(
        engine: &'a Engine,
        archive: &'a Archive,
        password: Option<&'a Password>,
        journal: &'a Journal,
        cancel: &'a CancellationToken,
    ) -> Result<Self> {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        // once more: a conflict may have waited a long time for its answer
        archive.check_unchanged()?;
        let folder = archive
            .path
            .parent()
            .ok_or_else(|| io_error(io::ErrorKind::NotFound.into()))?;
        let staging = Staging::create(folder, journal).map_err(io_error)?;
        let name = archive.path.file_name().expect("an archive has a name");
        let copy = staging.path().join(name);
        if archive.headers == Headers::RawAttributes {
            let tar = BufReader::new(File::open(&archive.path).map_err(io_error)?);
            let mut out = BufWriter::new(File::create(&copy).map_err(io_error)?);
            tar_headers::tidy(tar, &mut out).map_err(io_error)?;
            out.flush().map_err(io_error)?;
        } else {
            fs::copy(&archive.path, &copy).map_err(io_error)?;
        }
        let this = Rewrite {
            engine,
            archive,
            password,
            cancel,
            staging,
            copy,
        };
        this.plain_paths().await?;
        Ok(this)
    }

    /// 7zz lists `./docs` (what `tar -cf x.tar .` writes) or `/docs`, but does
    /// not find them again when asked to delete or replace them: they are
    /// first renamed without what comes before the first folder.
    async fn plain_paths(&self) -> Result<()> {
        let tree = &self.archive.tree;
        let mut prefixes = BTreeSet::new();
        for id in tree.ids() {
            let Some(listed) = &tree.node(id).listed else {
                continue;
            };
            let start = plain_start(listed);
            if start > 0 {
                let len = listed[start..].iter().position(|b| *b == b'/');
                let end = len.map_or(listed.len(), |len| start + len);
                prefixes.insert((listed[..end].to_vec(), listed[start..end].to_vec()));
            }
        }
        let pairs: Vec<Pair> = prefixes.into_iter().collect();
        self.rename(&pairs, None).await
    }

    /// The path of `id` in the copy, as 7zz takes it.
    pub fn path_of(&self, id: NodeId) -> Vec<u8> {
        let listed = self.archive.tree.raw_path(id);
        listed[plain_start(&listed)..].to_vec()
    }

    fn arguments(&self, args: &[&str]) -> Vec<OsString> {
        let mut all: Vec<OsString> = args.iter().map(OsString::from).collect();
        all.extend(["-bso0", "-bse2", "-spd", "-scsUTF-8"].map(OsString::from));
        if self.password.is_some() {
            all.push("-p".into());
        }
        // without it, 7zz would write the names of a 7z in clear
        if self.archive.names_hidden && self.archive.format == "7z" {
            all.push("-mhe=on".into());
        }
        all
    }

    fn options<'o>(&'o self, cwd: Option<&'o Path>, progress: OnProgress<'o>) -> RunOptions<'o> {
        RunOptions {
            progress,
            cwd,
            password: self.password,
            // a 7z whose names are hidden asks for it to be read, then to be rewritten
            password_lines: 2,
            cancel: Some(self.cancel),
            ..RunOptions::default()
        }
    }

    /// Runs `command` on names given `group` by `group`, which stay together.
    async fn run_on<'o>(
        &'o self,
        command: &str,
        names: &[&[u8]],
        group: usize,
        progress: OnProgress<'o>,
    ) -> Result<()> {
        if names.is_empty() {
            return Ok(());
        }
        let shown = if progress.is_some() { "-bsp1" } else { "-bsp0" };
        let mut args = self.arguments(&[command, shown]);
        args.push(self.copy.clone().into());
        let _list = name_arguments(self.engine, names, group, &mut args)?;
        let output = self.engine.run(&args, self.options(None, progress)).await?;
        succeed(output)
    }

    /// Deletes entries; a folder goes with everything below, listed or implied.
    pub async fn delete<'o>(&'o self, paths: &[Vec<u8>], progress: OnProgress<'o>) -> Result<()> {
        let names: Vec<&[u8]> = paths.iter().map(Vec::as_slice).collect();
        self.run_on("d", &names, 1, progress).await
    }

    /// Renames entries; a folder takes everything below along. Each entry is
    /// renamed once, by the first pair that matches it: never chained.
    pub async fn rename<'o>(&'o self, pairs: &[Pair], progress: OnProgress<'o>) -> Result<()> {
        let names: Vec<&[u8]> = pairs
            .iter()
            .filter(|(from, to)| from != to)
            .flat_map(|(from, to)| [from.as_slice(), to.as_slice()])
            .collect();
        self.run_on("rn", &names, 2, progress).await
    }

    /// Adds `names` at the root of the archive, from the folder that holds them.
    pub async fn add<'o>(
        &'o self,
        parent: &'o Path,
        names: &[&OsStr],
        extra: Vec<OsString>,
        progress: OnProgress<'o>,
    ) -> Result<Output> {
        let list = self
            .engine
            .list_file(names.iter().map(|name| name.as_bytes()))?;
        let mut args = self.arguments(&["a", "-bsp1", "-snl", "-ssp"]);
        if self.archive.format == "zip" {
            args.push("-mcu=on".into());
            if self.password.is_some() {
                args.push("-mem=AES256".into());
            }
        }
        // the copy being written is never part of itself
        if let Some(own) = self.staging.path().file_name() {
            let mut exclude = OsString::from("-xr!");
            exclude.push(own);
            args.push(exclude);
        }
        args.extend(extra);
        args.push(self.copy.clone().into());
        args.push(list.include_arg());
        self.engine
            .run(&args, self.options(Some(parent), progress))
            .await
    }

    /// Adds empty folders at the root, under temporary names. Returns what
    /// renames them to `paths`.
    pub async fn add_folders(&self, paths: &[Vec<u8>]) -> Result<Vec<Pair>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        // outside the staging folder's own name, which `add` leaves out
        let parent = tempfile::tempdir_in(self.staging.path()).map_err(io_error)?;
        let mut pairs = Vec::new();
        for (i, path) in paths.iter().enumerate() {
            let name = temporary("new", i);
            fs::create_dir(parent.path().join(OsStr::from_bytes(&name))).map_err(io_error)?;
            pairs.push((name, path.clone()));
        }
        let names: Vec<&OsStr> = pairs
            .iter()
            .map(|(name, _)| OsStr::from_bytes(name))
            .collect();
        succeed(self.add(parent.path(), &names, Vec::new(), None).await?)?;
        Ok(pairs)
    }

    /// Reads the copy back, checks that `gone` left and that `there` came,
    /// then puts it in the archive's place.
    pub async fn commit(self, gone: &[Vec<u8>], there: &[Vec<u8>]) -> Result<Box<Archive>> {
        let archive = self.archive;
        let password = self.password.filter(|_| archive.names_hidden);
        let opened = Archive::open(self.engine, &self.copy, password, Some(self.cancel)).await?;
        let Opened::Open(mut fresh) = opened else {
            return Err(AppError::WrongPasswordOrCorrupt);
        };
        let unexpected = |detail: &str| AppError::Engine {
            code: 0,
            detail: detail.to_owned(),
        };
        if fresh.warning.is_some() {
            return Err(unexpected("the new archive reads with a warning"));
        }
        let now = fresh.tree.index();
        let there: HashSet<String> = there.iter().map(|path| path_key(path)).collect();
        if !there.iter().all(|path| now.contains_key(path)) {
            return Err(unexpected("an item is missing from the new archive"));
        }
        if gone
            .iter()
            .map(|path| path_key(path))
            .any(|path| now.contains_key(&path) && !there.contains(&path))
        {
            return Err(unexpected("an item is still in the new archive"));
        }
        carry_attributes(&archive.path, &self.copy).map_err(io_error)?;
        if self.cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        // modified while 7zz worked: that change must not be lost
        archive.check_unchanged()?;
        fs::rename(&self.copy, &archive.path).map_err(io_error)?;
        fresh.path.clone_from(&archive.path);
        fresh.name.clone_from(&archive.name);
        fresh.names_hidden = archive.names_hidden;
        Ok(fresh)
    }
}

/// A name no entry has: for what waits at the root between two renames.
pub(crate) fn temporary(what: &str, i: usize) -> Vec<u8> {
    format!(".furozip-{what}-{}-{i}", std::process::id()).into_bytes()
}

/// Where the first component starts: after any `/` and `./`.
fn plain_start(listed: &[u8]) -> usize {
    let mut start = 0;
    loop {
        let rest = &listed[start..];
        if rest.starts_with(b"/") {
            start += 1;
        } else if rest.starts_with(b"./") {
            start += 2;
        } else {
            return start;
        }
    }
}

/// Names for 7zz: in a list file, or as arguments for those that are not
/// UTF-8 (legacy ZIP names on Linux), which a list file cannot hold.
fn name_arguments(
    engine: &Engine,
    names: &[&[u8]],
    group: usize,
    args: &mut Vec<OsString>,
) -> Result<Option<ListFile>> {
    let is_text = |names: &&[&[u8]]| names.iter().all(|n| std::str::from_utf8(n).is_ok());
    let (text, legacy): (Vec<_>, Vec<_>) = names.chunks(group).partition(is_text);
    let mut list = None;
    if !text.is_empty() {
        let file = engine.list_file(text.into_iter().flatten().copied())?;
        args.push(file.include_arg());
        list = Some(file);
    }
    if !legacy.is_empty() {
        // after this, neither a dash nor an @ means anything
        args.push("--".into());
        args.extend(
            legacy
                .into_iter()
                .flatten()
                .map(|name| OsString::from_vec(name.to_vec())),
        );
    }
    Ok(list)
}

pub(crate) fn succeed(output: Output) -> Result<()> {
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

/// 7zz writes a new file: the archive's permissions, its Finder tags and its
/// quarantine would be lost.
fn carry_attributes(from: &Path, to: &Path) -> io::Result<()> {
    fs::set_permissions(to, fs::metadata(from)?.permissions())?;
    let mut list = vec![0u8; rustix::fs::listxattr_query(from).unwrap_or(0)];
    let len = rustix::fs::listxattr(from, &mut list[..]).unwrap_or(0);
    for name in list[..len].split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let name = OsStr::from_bytes(name);
        let size = rustix::fs::getxattr_query(from, name).unwrap_or(0);
        let mut value = vec![0u8; size];
        let Ok(len) = rustix::fs::getxattr(from, name, &mut value[..]) else {
            continue;
        };
        // some belong to the system (com.apple.provenance): it sets its own
        let _ = rustix::fs::setxattr(to, name, &value[..len], rustix::fs::XattrFlags::empty());
    }
    // this one must not be lost: Gatekeeper relies on it
    match quarantine_of(from) {
        Some(value) => set_quarantine(to, &value),
        None => Ok(()),
    }
}

/// Settles name conflicts in the folder items arrive in, one by one, as the
/// Finder does.
pub(crate) struct Arrivals<'t> {
    tree: &'t Tree,
    into: NodeId,
    folder: String,
    taken: Vec<String>,
    remembered: Option<ConflictChoice>,
    /// Entries to delete: replaced by what arrives.
    pub replaced: Vec<NodeId>,
    pub skipped: u32,
}

impl<'t> Arrivals<'t> {
    pub fn new(archive: &'t Archive, into: NodeId, answer: Option<ConflictChoice>) -> Self {
        let tree = &archive.tree;
        Arrivals {
            tree,
            into,
            folder: if into == NodeId::ROOT {
                archive.name.clone()
            } else {
                tree.node(into).name.to_string()
            },
            taken: tree
                .node(into)
                .children
                .iter()
                .map(|&id| tree.node(id).name.to_string())
                .collect(),
            remembered: answer,
            replaced: Vec::new(),
            skipped: 0,
        }
    }

    /// The name an item gets in the folder; `None`: skipped. `name`: as it
    /// is stored, `shown`: as it is displayed.
    pub async fn settle(
        &mut self,
        name: &[u8],
        shown: &str,
        incoming: ItemInfo,
        reporter: &mut impl Reporter,
    ) -> Result<Option<Vec<u8>>> {
        let is_dir = incoming.kind == RowKind::Dir;
        let mut to = name.to_vec();
        if self.taken.iter().any(|t| names::same(t, shown)) {
            let existing = self
                .tree
                .node(self.into)
                .children
                .iter()
                .copied()
                .filter(|id| !self.replaced.contains(id))
                .find(|&id| names::same(&self.tree.node(id).name, shown));
            let choice = match (self.remembered, existing) {
                (Some(choice), Some(_)) => choice,
                // the name of something that arrived just before: both stay
                (_, None) => ConflictChoice::KeepBoth,
                (None, Some(existing)) => {
                    let conflict = Conflict {
                        name: shown.to_owned(),
                        folder: self.folder.clone(),
                        existing: node_info(self.tree, existing),
                        incoming,
                        replaces_folders: true,
                    };
                    let answer = reporter
                        .conflict(conflict)
                        .await
                        .ok_or(AppError::Cancelled)?;
                    if answer.apply_to_all {
                        self.remembered = Some(answer.choice);
                    }
                    answer.choice
                }
            };
            match choice {
                ConflictChoice::Replace => self.replaced.extend(existing),
                ConflictChoice::KeepBoth => {
                    to = (2u32..)
                        .map(|n| numbered(name, is_dir, n))
                        .find(|candidate| {
                            let (candidate, _) = names::display(candidate);
                            !self.taken.iter().any(|t| names::same(t, &candidate))
                        })
                        .expect("a free name exists");
                }
                ConflictChoice::Skip => {
                    self.skipped += 1;
                    return Ok(None);
                }
            }
        }
        self.taken.push(names::display(&to).0);
        Ok(Some(to))
    }
}

/// An entry of the archive, described as the conflict dialog shows it.
pub(crate) fn node_info(tree: &Tree, id: NodeId) -> ItemInfo {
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

/// `folder/name`, or `name` at the root.
pub(crate) fn join(folder: &[u8], name: &[u8]) -> Vec<u8> {
    if folder.is_empty() {
        name.to_vec()
    } else {
        [folder, b"/", name].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_before_the_first_folder() {
        assert_eq!(plain_start(b"docs/a"), 0);
        assert_eq!(plain_start(b"./docs/a"), 2);
        assert_eq!(plain_start(b"././docs"), 4);
        assert_eq!(plain_start(b"/etc/hosts"), 1);
        assert_eq!(plain_start(b".hidden"), 0);
        assert_eq!(plain_start(b"../up"), 0);
    }

    #[test]
    fn follows_what_moved() {
        let updated = Updated {
            moved: vec![(b"docs".to_vec(), b"papers".to_vec())],
            ..Updated::nothing(0)
        };
        assert_eq!(updated.follow(b"docs"), b"papers");
        assert_eq!(updated.follow(b"docs/sub/x"), b"papers/sub/x");
        assert_eq!(updated.follow(b"docs2"), b"docs2");
        assert_eq!(updated.follow(b""), b"");
    }

    #[test]
    fn permissions_and_attributes_are_carried() {
        use std::os::unix::fs::PermissionsExt;
        // not in /tmp, which may be a tmpfs without user attributes
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&from, "a").unwrap();
        fs::write(&to, "b").unwrap();
        fs::set_permissions(&from, fs::Permissions::from_mode(0o640)).unwrap();
        let flags = rustix::fs::XattrFlags::empty();
        let tagged = rustix::fs::setxattr(&from, "user.tag", b"blue", flags).is_ok();
        carry_attributes(&from, &to).unwrap();
        assert_eq!(
            fs::metadata(&to).unwrap().permissions().mode() & 0o777,
            0o640
        );
        if tagged {
            let mut value = [0u8; 8];
            let len = rustix::fs::getxattr(&to, "user.tag", &mut value[..]).unwrap();
            assert_eq!(&value[..len], b"blue");
        }
    }
}
