//! Opening an archive: list it, recognise a compressed tarball, build the tree,
//! read ZIP / 7z link targets, run the safety pre-check.
//!
//! State machine seen from the UI (step 4/6):
//! `open(None)` → [`Opened::Locked`] when the names are hidden; then
//! `open(Some(password))` → open, or `WrongPasswordOrCorrupt` to retry.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use crate::engine::{CancellationToken, Engine, RunOptions, Status};
use crate::error::{AppError, Result};
use crate::listing::{self, Cipher, EntryKind, Listing};
use crate::safety::{self, UnsafeEntry};
use crate::secret::Password;
use crate::tar_headers::{self, Headers};
use crate::tree::{NodeId, Tree};

/// Single-stream codecs that commonly wrap a tar.
const STREAM_FORMATS: [&str; 7] = ["gzip", "bzip2", "xz", "zstd", "lzma", "Z", "lzip"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Encryption {
    None,
    /// Weak: shown as « Chiffrement faible ».
    ZipCrypto,
    Aes,
    Mixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Direct,
    /// A compressed tarball, read through `7zz x -so | 7zz … -si -ttar`.
    Piped,
}

pub struct Archive {
    pub path: PathBuf,
    /// File name, for display.
    pub name: String,
    /// `7z`, `zip`, `tar.gz`, `Rar5`…
    pub format: String,
    pub access: Access,
    pub tree: Tree,
    /// Opened with a password because the listing itself was encrypted.
    pub names_hidden: bool,
    /// Some entries are encrypted: extraction will need the password.
    pub content_encrypted: bool,
    pub encryption: Encryption,
    /// Non-empty: Furozip refuses to extract anything from this archive.
    pub unsafe_entries: Vec<UnsafeEntry>,
    /// Exit-1 warnings from the listing, for logs.
    pub warning: Option<String>,
    /// Whether 7zz agrees to change it: for a TAR.
    pub headers: Headers,
    /// The file as it was when it was read: [`Archive::check_unchanged`].
    pub stamp: Stamp,
}

/// Tells a file from a later version of it. Not its inode: some network and
/// FUSE volumes give the same file a new one each time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stamp {
    size: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn of(meta: &std::fs::Metadata) -> Self {
        Stamp {
            size: meta.len(),
            modified: meta.modified().ok(),
        }
    }
}

pub enum Opened {
    Open(Box<Archive>),
    /// The names are hidden: ask for the password, then open again.
    Locked,
}

/// What the UI needs to know about an open archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveSummary {
    pub name: String,
    pub format: String,
    pub encryption: Encryption,
    pub names_hidden: bool,
    pub content_encrypted: bool,
    /// Listing entries (implicit folders not counted).
    pub entries: usize,
    pub total_size: u64,
    pub root_count: usize,
    pub unsafe_entries: Vec<UnsafeEntry>,
    /// Files can be added to it ([`crate::update::updatable`]).
    pub updatable: bool,
}

fn metadata(path: &Path) -> Result<std::fs::Metadata> {
    std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => AppError::ArchiveMissing {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        },
        _ => AppError::io("open archive", e),
    })
}

impl Archive {
    /// Pass a password only once a first `open(None)` returned [`Opened::Locked`].
    pub async fn open(
        engine: &Engine,
        path: &Path,
        password: Option<&Password>,
        cancel: Option<&CancellationToken>,
    ) -> Result<Opened> {
        // Absolute, so it can never be read as a switch. Entry names never go in
        // argv either: they travel in list files (an entry may be called "-y").
        let path = &std::path::absolute(path).map_err(|e| AppError::io("archive path", e))?;
        // 7zz reports a missing file as a generic exit 2: check first, for a clear
        // message. Stamped before it is read: a change meanwhile is noticed later
        let meta = metadata(path)?;
        let stamp = Stamp::of(&meta);
        if meta.is_dir() {
            return Err(AppError::io(
                "open archive",
                "this is a folder, not an archive",
            ));
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let args: Vec<OsString> = vec!["l".into(), "-slt".into(), path.into()];
        let out = engine
            .run(
                &args,
                RunOptions {
                    password,
                    cancel,
                    ..Default::default()
                },
            )
            .await?;
        let warning = match out.status {
            Status::Ok => None,
            Status::Warning(w) => Some(w),
            Status::NeedsPassword if password.is_none() => return Ok(Opened::Locked),
            Status::NeedsPassword => return Err(AppError::WrongPasswordOrCorrupt),
            Status::Failed(e) => return Err(e),
        };
        let mut listing = parse(&out.stdout)?;
        let mut format = listing.info.format.clone();
        let mut access = Access::Direct;
        let mut fallback = inner_name(&name);

        if STREAM_FORMATS.contains(&format.as_str()) && listing.entries.len() == 1 {
            let inner = listing.entries[0]
                .path
                .clone()
                .unwrap_or_else(|| fallback.clone().into_bytes());
            if inner.to_ascii_lowercase().ends_with(b".tar") {
                let piped = engine
                    .run(
                        ["l", "-slt", "-si", "-ttar"],
                        RunOptions {
                            piped_from: Some(path),
                            cancel,
                            ..Default::default()
                        },
                    )
                    .await?;
                match piped.status {
                    Status::Failed(e) if piped.upstream_failed => return Err(e),
                    Status::Ok | Status::Warning(_) => {
                        // 7zz reads any stream as an empty tar (exit 0): an
                        // empty result means "not a tar", keep the single file
                        let inner = parse(&piped.stdout)?;
                        if !inner.entries.is_empty() {
                            listing = inner;
                            format = format!("tar.{}", short_codec(&format));
                            access = Access::Piped;
                            fallback = String::new();
                        }
                    }
                    // not a tar after all: show the single compressed file
                    _ => {}
                }
            }
        }

        let headers = if listing.info.warned && format == "tar" {
            let file = std::fs::File::open(path).map_err(|e| AppError::io("open archive", e))?;
            tar_headers::inspect(std::io::BufReader::new(file))
        } else {
            Headers::Sound
        };
        let encryption = encryption(&listing);
        let content_encrypted = listing.entries.iter().any(|e| e.encrypted);
        let mut tree = Tree::build(&listing, &fallback);
        if access == Access::Direct {
            read_link_targets(engine, path, &mut tree, password, cancel).await?;
        }
        let unsafe_entries = safety::precheck(&tree);

        Ok(Opened::Open(Box::new(Archive {
            path: path.to_path_buf(),
            name,
            format,
            access,
            tree,
            names_hidden: password.is_some(),
            content_encrypted,
            encryption,
            unsafe_entries,
            warning,
            headers,
            stamp,
        })))
    }

    /// Whether the archive is still where it was opened, and still the same
    /// file. Asked first by all that reads or writes it again. Moved or
    /// deleted, 7zz would only say « exit 2 »; replaced or modified, the
    /// listing on screen would be wrong: a file could be overwritten without
    /// a question.
    pub fn check_unchanged(&self) -> Result<()> {
        if Stamp::of(&metadata(&self.path)?) == self.stamp {
            Ok(())
        } else {
            Err(AppError::ArchiveChanged {
                name: self.name.clone(),
            })
        }
    }

    /// Checks a password against the content, for an archive whose names are
    /// visible: 7zz tests the smallest encrypted file (`t` decompresses it and
    /// checks its CRC, so a ZipCrypto header that matches by chance is caught).
    pub async fn check_password(
        &self,
        engine: &Engine,
        password: &Password,
        cancel: Option<&CancellationToken>,
    ) -> Result<()> {
        password.validate()?;
        self.check_unchanged()?;
        // prefer a file with data: an empty one proves little
        let probe = self
            .tree
            .entries()
            .iter()
            .flatten()
            .copied()
            .filter(|id| {
                let n = self.tree.node(*id);
                n.encrypted && n.kind == EntryKind::File
            })
            .min_by_key(|id| match self.tree.node(*id).size {
                Some(0) => u64::MAX - 1,
                Some(size) => size,
                None => u64::MAX,
            });
        let Some(probe) = probe else {
            return Ok(());
        };
        let name = self.tree.raw_path(probe);
        let below = [name.as_slice(), b"/"].concat();
        let include = engine.list_file([name.as_slice()])?;
        let exclude = engine.list_file([below.as_slice()])?;
        let args: Vec<OsString> = vec![
            "t".into(),
            "-bso1".into(),
            "-bse2".into(),
            "-bsp0".into(),
            "-spd".into(),
            "-scsUTF-8".into(),
            exclude.exclude_arg(),
            self.path.clone().into(),
            include.include_arg(),
        ];
        let out = engine
            .run(
                &args,
                RunOptions {
                    password: Some(password),
                    cancel,
                    ..Default::default()
                },
            )
            .await?;
        match out.status {
            Status::Ok | Status::Warning(_) => Ok(()),
            Status::NeedsPassword => Err(AppError::WrongPasswordOrCorrupt),
            Status::Failed(e) => Err(e),
        }
    }

    pub fn summary(&self) -> ArchiveSummary {
        let root = self.tree.node(NodeId::ROOT);
        ArchiveSummary {
            name: self.name.clone(),
            format: self.format.clone(),
            encryption: self.encryption,
            names_hidden: self.names_hidden,
            content_encrypted: self.content_encrypted,
            entries: self.tree.entries().iter().flatten().count(),
            total_size: root.size.unwrap_or(0),
            root_count: root.children.len(),
            unsafe_entries: self.unsafe_entries.clone(),
            updatable: crate::update::updatable(self),
        }
    }
}

fn parse(stdout: &[u8]) -> Result<Listing> {
    listing::parse(stdout).map_err(|e| AppError::Unreadable {
        detail: e.to_string(),
    })
}

fn encryption(listing: &Listing) -> Encryption {
    let (mut weak, mut strong) = (false, false);
    for e in listing.entries.iter().filter(|e| e.encrypted) {
        match e.cipher {
            Cipher::ZipCrypto => weak = true,
            _ => strong = true,
        }
    }
    match (weak, strong) {
        (false, false) => Encryption::None,
        (true, false) => Encryption::ZipCrypto,
        (false, true) => Encryption::Aes,
        (true, true) => Encryption::Mixed,
    }
}

/// Name of the stream inside `x.tar.gz` when the codec stores none (bzip2, xz):
/// "x.tar.bz2" → "x.tar", "x.tgz" → "x.tar".
fn inner_name(file_name: &str) -> String {
    let Some((stem, ext)) = file_name.rsplit_once('.') else {
        return file_name.to_owned();
    };
    match ext.to_ascii_lowercase().as_str() {
        "tgz" | "taz" | "tbz" | "tbz2" | "tb2" | "txz" | "tzst" | "tlz" => format!("{stem}.tar"),
        _ => stem.to_owned(),
    }
}

fn short_codec(format: &str) -> &'static str {
    match format {
        "gzip" => "gz",
        "bzip2" => "bz2",
        "xz" => "xz",
        "zstd" => "zst",
        "lzma" => "lzma",
        "Z" => "Z",
        _ => "lz",
    }
}

/// ZIP and 7z store a symlink's target as its data, not in the listing
/// (docs/engine.md, row 26). Read them all in one `x -so` run and split the
/// output by the listed sizes, in archive order. Left unknown when that is not
/// possible (encrypted without a password, sizes missing): the staging check
/// still applies at extraction.
async fn read_link_targets(
    engine: &Engine,
    path: &Path,
    tree: &mut Tree,
    password: Option<&Password>,
    cancel: Option<&CancellationToken>,
) -> Result<()> {
    let links: Vec<NodeId> = tree
        .entries()
        .iter()
        .flatten()
        .copied()
        .filter(|id| {
            let n = tree.node(*id);
            n.kind == EntryKind::Symlink && n.link.is_none() && (password.is_some() || !n.encrypted)
        })
        .collect();
    if links.is_empty() {
        return Ok(());
    }
    let mut sizes = Vec::with_capacity(links.len());
    for id in &links {
        match tree.node(*id).size {
            Some(size) if size <= 4096 => sizes.push(size as usize),
            _ => return Ok(()),
        }
    }
    let names: Vec<Vec<u8>> = links.iter().map(|id| tree.raw_path(*id)).collect();
    // a selected name drags in everything below it: exclude "name/"
    let below: Vec<Vec<u8>> = names
        .iter()
        .map(|n| [n.as_slice(), b"/"].concat())
        .collect();
    let include = engine.list_file(names.iter().map(Vec::as_slice))?;
    let exclude = engine.list_file(below.iter().map(Vec::as_slice))?;
    let args: Vec<OsString> = vec![
        "x".into(),
        "-so".into(),
        "-bsp0".into(),
        "-spd".into(),
        "-scsUTF-8".into(),
        exclude.exclude_arg(),
        path.into(),
        include.include_arg(),
    ];
    let out = engine
        .run(
            &args,
            RunOptions {
                password,
                cancel,
                ..Default::default()
            },
        )
        .await?;
    if !matches!(out.status, Status::Ok | Status::Warning(_))
        || out.stdout.len() != sizes.iter().sum::<usize>()
    {
        return Ok(());
    }
    let mut at = 0;
    for (id, size) in links.into_iter().zip(sizes) {
        let target = out.stdout[at..at + size].to_vec();
        at += size;
        tree.set_link(id, target);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inner_names() {
        assert_eq!(inner_name("x.tar.bz2"), "x.tar");
        assert_eq!(inner_name("x.tar.xz"), "x.tar");
        assert_eq!(inner_name("Backup.TGZ"), "Backup.tar");
        assert_eq!(inner_name("notes.txt.gz"), "notes.txt");
        assert_eq!(inner_name("noext"), "noext");
    }
}
