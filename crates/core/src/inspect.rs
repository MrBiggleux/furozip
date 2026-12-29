//! What the inspector shows: one entry's details, a selection's totals, and
//! whether an entry can be previewed. Previews are read with `x -so`: the data
//! goes from 7zz's stdout to memory, never to the disk.

use std::collections::HashSet;
use std::ffi::OsString;

use serde::Serialize;

use crate::archive::{Access, Archive};
use crate::engine::{CancellationToken, Engine, RunOptions, Status};
use crate::error::{AppError, Result};
use crate::listing::EntryKind;
use crate::secret::Password;
use crate::tree::{NodeId, RowKind, Tree};

/// Images larger than this are not previewed.
pub const IMAGE_LIMIT: u64 = 32 * 1024 * 1024;
/// Text previews show the start of the file, up to this many bytes.
pub const TEXT_LIMIT: u64 = 256 * 1024;
/// The grid view reads images up to this size for its thumbnails; larger
/// ones keep their type icon.
pub const THUMBNAIL_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PreviewKind {
    /// A folder, a link, or a type Furozip does not preview.
    None,
    Image {
        mime: String,
    },
    /// The first [`TEXT_LIMIT`] bytes, as UTF-8.
    Text {
        truncated: bool,
    },
    TooLarge {
        limit: u64,
    },
    /// Encrypted, and the session has no password yet.
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Contents {
    pub files: u32,
    pub folders: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub id: NodeId,
    /// Empty for the archive's root: the UI shows the archive's name.
    pub name: String,
    pub kind: RowKind,
    /// The folder holding it, from the root ("" at the root).
    pub folder: String,
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub modified: Option<i64>,
    pub encrypted: bool,
    /// As listed: "Deflate", "LZMA2:24 7zAES:19"…
    pub method: Option<String>,
    /// Eight hex digits.
    pub crc: Option<String>,
    /// Unix permission bits.
    pub mode: Option<u16>,
    pub link: Option<String>,
    /// Folders: what they hold, at every depth.
    pub contents: Option<Contents>,
    pub preview: PreviewKind,
}

/// Several entries selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub items: u32,
    /// Everything the items hold, at every depth, counted once.
    pub contents: Contents,
    pub size: u64,
    pub packed: u64,
}

fn row_kind(kind: EntryKind) -> RowKind {
    match kind {
        EntryKind::File => RowKind::File,
        EntryKind::Dir => RowKind::Dir,
        EntryKind::Symlink => RowKind::Link,
    }
}

pub fn details(archive: &Archive, id: NodeId, has_password: bool) -> Details {
    let tree = &archive.tree;
    let node = tree.node(id);
    let contents = (node.kind == EntryKind::Dir).then(|| {
        let below = tree.subtree(id);
        count(tree, below.iter().skip(1).copied())
    });
    Details {
        id,
        name: node.name.to_string(),
        kind: row_kind(node.kind),
        folder: if id == NodeId::ROOT {
            String::new()
        } else {
            tree.display_path(NodeId::ROOT, node.parent)
        },
        size: node.size,
        packed: node.packed,
        modified: node.modified,
        encrypted: node.encrypted,
        method: tree.method(id).map(str::to_owned),
        crc: node.crc.map(|c| format!("{c:08X}")),
        mode: node.mode,
        link: node
            .link
            .as_deref()
            .map(|l| String::from_utf8_lossy(l).into_owned()),
        contents,
        preview: preview_kind(archive, id, has_password),
    }
}

fn count(tree: &Tree, ids: impl Iterator<Item = NodeId>) -> Contents {
    let (mut files, mut folders) = (0u32, 0u32);
    for id in ids {
        if tree.node(id).kind == EntryKind::Dir {
            folders += 1;
        } else {
            files += 1;
        }
    }
    Contents { files, folders }
}

/// Totals of a selection. A search can select a folder and something inside
/// it: everything is counted once.
pub fn summary(tree: &Tree, ids: &[NodeId]) -> Summary {
    let mut seen: HashSet<NodeId> = HashSet::new();
    let (mut size, mut packed) = (0u64, 0u64);
    for &id in ids {
        if tree.get(id).is_none() {
            continue;
        }
        for below in tree.subtree(id) {
            if !seen.insert(below) {
                continue;
            }
            let node = tree.node(below);
            if node.kind != EntryKind::Dir {
                size += node.size.unwrap_or(0);
                packed += node.packed.unwrap_or(0);
            }
        }
    }
    Summary {
        items: ids.len() as u32,
        contents: count(tree, seen.iter().copied()),
        size,
        packed,
    }
}

pub fn preview_kind(archive: &Archive, id: NodeId, has_password: bool) -> PreviewKind {
    let node = archive.tree.node(id);
    if node.kind != EntryKind::File || node.hardlink.is_some() {
        return PreviewKind::None;
    }
    let kind = if let Some(mime) = image_mime(&node.name) {
        match node.size {
            Some(size) if size > IMAGE_LIMIT => {
                return PreviewKind::TooLarge { limit: IMAGE_LIMIT };
            }
            _ => PreviewKind::Image {
                mime: mime.to_owned(),
            },
        }
    } else if is_text(&node.name) {
        PreviewKind::Text {
            truncated: node.size.is_some_and(|s| s > TEXT_LIMIT),
        }
    } else {
        return PreviewKind::None;
    };
    if (node.encrypted || archive.names_hidden) && !has_password {
        PreviewKind::Locked
    } else {
        kind
    }
}

fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// What WebKit shows in an `<img>`. SVG is safe there: no script runs in an image.
fn image_mime(name: &str) -> Option<&'static str> {
    Some(match extension(name)?.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "tif" | "tiff" => "image/tiff",
        "heic" | "heif" => "image/heic",
        "avif" => "image/avif",
        _ => return None,
    })
}

#[rustfmt::skip]
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "text", "md", "markdown", "rst", "adoc", "log", "csv", "tsv", "json", "jsonc", "xml",
    "yaml", "yml", "toml", "ini", "cfg", "conf", "properties", "env", "html", "htm", "css",
    "scss", "less", "js", "mjs", "cjs", "ts", "tsx", "jsx", "vue", "svelte", "py", "rb", "php",
    "pl", "lua", "r", "rs", "go", "c", "h", "cc", "cpp", "hpp", "cs", "fs", "java", "kt", "kts",
    "swift", "m", "mm", "scala", "dart", "sh", "bash", "zsh", "fish", "ps1", "bat", "cmd", "sql",
    "graphql", "proto", "gradle", "cmake", "mk", "srt", "vtt", "tex", "bib", "diff", "patch",
    "plist", "strings", "csproj", "sln", "xaml", "razor", "cshtml",
];

const TEXT_NAMES: &[&str] = &[
    "readme",
    "license",
    "licence",
    "copying",
    "authors",
    "changelog",
    "changes",
    "notice",
    "makefile",
    "dockerfile",
    "gemfile",
    "rakefile",
    "procfile",
    ".gitignore",
    ".gitattributes",
    ".editorconfig",
];

fn is_text(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    TEXT_NAMES.contains(&lower.as_str())
        || extension(name).is_some_and(|ext| TEXT_EXTENSIONS.contains(&ext.as_str()))
}

impl Archive {
    /// The data of a previewable file: the whole image, or the start of a text.
    /// Encrypted data needs the password.
    pub async fn read_preview(
        &self,
        engine: &Engine,
        id: NodeId,
        password: Option<&Password>,
        cancel: Option<&CancellationToken>,
    ) -> Result<Vec<u8>> {
        let (limit, exact) = match preview_kind(self, id, password.is_some()) {
            PreviewKind::Image { .. } => (IMAGE_LIMIT, true),
            PreviewKind::Text { .. } => (TEXT_LIMIT, false),
            PreviewKind::Locked => return Err(AppError::PasswordRequired),
            PreviewKind::None | PreviewKind::TooLarge { .. } => {
                return Err(AppError::io("preview", "not previewable"));
            }
        };
        self.read_start(engine, id, password, cancel, limit, exact)
            .await
    }

    /// The data of an image for a thumbnail, up to [`THUMBNAIL_LIMIT`].
    /// Anything else, or a larger image, is refused without running 7zz.
    pub async fn read_thumbnail(
        &self,
        engine: &Engine,
        id: NodeId,
        password: Option<&Password>,
        cancel: Option<&CancellationToken>,
    ) -> Result<Vec<u8>> {
        match preview_kind(self, id, password.is_some()) {
            PreviewKind::Image { .. } => {}
            PreviewKind::Locked => return Err(AppError::PasswordRequired),
            _ => return Err(AppError::io("thumbnail", "not an image")),
        }
        if self.tree.node(id).size.is_some_and(|s| s > THUMBNAIL_LIMIT) {
            return Err(AppError::io("thumbnail", "too large"));
        }
        self.read_start(engine, id, password, cancel, THUMBNAIL_LIMIT, true)
            .await
    }

    /// Up to `limit` bytes of a file, from 7zz's stdout. `exact`: more than
    /// `limit` is an error (an image must be whole), else it is cut.
    async fn read_start(
        &self,
        engine: &Engine,
        id: NodeId,
        password: Option<&Password>,
        cancel: Option<&CancellationToken>,
        limit: u64,
        exact: bool,
    ) -> Result<Vec<u8>> {
        self.check_unchanged()?;
        let name = self.tree.raw_path(id);
        let below = [name.as_slice(), b"/"].concat();
        let include = engine.list_file([name.as_slice()])?;
        let exclude = engine.list_file([below.as_slice()])?;
        let piped = self.access == Access::Piped;
        let mut args: Vec<OsString> = ["x", "-so", "-bsp0", "-bse2", "-spd", "-scsUTF-8"]
            .into_iter()
            .map(OsString::from)
            .collect();
        if piped {
            args.extend(["-si".into(), "-ttar".into()]);
        }
        args.push(exclude.exclude_arg());
        if !piped {
            args.push(self.path.clone().into());
        }
        args.push(include.include_arg());
        let out = engine
            .run(
                &args,
                RunOptions {
                    password: if piped { None } else { password },
                    piped_from: piped.then_some(self.path.as_path()),
                    cancel,
                    // one byte more than allowed tells a lying size from an exact one
                    stdout_limit: Some(limit as usize + 1),
                    ..Default::default()
                },
            )
            .await?;
        let mut data = match out.status {
            Status::Ok | Status::Warning(_) => out.stdout,
            Status::NeedsPassword if password.is_none() => return Err(AppError::PasswordRequired),
            Status::NeedsPassword => return Err(AppError::WrongPasswordOrCorrupt),
            Status::Failed(e) => return Err(e),
        };
        if data.len() as u64 > limit {
            if exact {
                // the listing announced less: a damaged or deceptive entry
                return Err(AppError::Unreadable {
                    detail: "larger than announced".into(),
                });
            }
            data.truncate(limit as usize);
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_by_name() {
        assert_eq!(image_mime("Photo.JPG"), Some("image/jpeg"));
        assert_eq!(image_mime("logo.svg"), Some("image/svg+xml"));
        assert_eq!(image_mime(".png"), None, "a hidden file named .png");
        assert_eq!(image_mime("archive.zip"), None);
        assert!(is_text("README"));
        assert!(is_text("notes.MD"));
        assert!(is_text("Program.cs"));
        assert!(is_text(".gitignore"));
        assert!(!is_text("photo.jpg"));
        assert!(!is_text("binary"));
    }
}
