//! Every archive is hostile. Two lines of defence, on top of 7zz's own:
//!
//! 1. [`precheck`], on the listing, before anything is extracted: any entry that
//!    would land outside the destination makes Furozip refuse the whole archive.
//! 2. [`verify_staging`], on the staging directory, before anything is moved to
//!    the destination: no link may lead outside, no special file may exist.
//!
//! See docs/engine.md ("What 7zz does with hostile entries").

use std::collections::HashMap;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Component, Path};

use serde::Serialize;

use crate::listing::EntryKind;
use crate::tree::{NodeId, Tree};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum UnsafeReason {
    /// `/etc/…`
    AbsolutePath,
    /// a `..` component
    ParentTraversal,
    /// control characters (line breaks…) in a name
    ControlCharacters,
    /// a symbolic or hard link whose target is absolute or leaves the archive root
    LinkOutside,
    /// an entry stored "inside" a symbolic link, or replacing one
    WriteThroughLink,
    /// a device, FIFO or socket
    SpecialFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct UnsafeEntry {
    /// Display path inside the archive (or the staging directory).
    pub path: String,
    pub reason: UnsafeReason,
}

/// Every unsafe entry of the archive. Symlinks whose target is unknown (ZIP and
/// 7z keep it in the data, see `archive`) are checked once their target is set.
pub fn precheck(tree: &Tree) -> Vec<UnsafeEntry> {
    let mut found = Vec::new();
    for id in tree.ids() {
        let node = tree.node(id);
        if node.implicit {
            continue; // an explicit entry below it carries the problem
        }
        let flag = |found: &mut Vec<UnsafeEntry>, reason| {
            found.push(UnsafeEntry {
                path: tree.display_path(NodeId::ROOT, id),
                reason,
            });
        };
        let raw = tree.raw_path(id);
        if raw.starts_with(b"/") {
            flag(&mut found, UnsafeReason::AbsolutePath);
        }
        if raw.split(|b| *b == b'/' || *b == b'\\').any(|c| c == b"..") {
            flag(&mut found, UnsafeReason::ParentTraversal);
        }
        if raw.iter().any(|b| *b < 0x20 || *b == 0x7f) {
            flag(&mut found, UnsafeReason::ControlCharacters);
        }
        if node.kind == EntryKind::Symlink
            && let Some(target) = &node.link
            && escapes(depth(tree, node.parent), target)
        {
            flag(&mut found, UnsafeReason::LinkOutside);
        }
        if let Some(target) = &node.hardlink
            && (target.starts_with(b"/") || target.split(|b| *b == b'/').any(|c| c == b".."))
        {
            flag(&mut found, UnsafeReason::LinkOutside);
        }
        if node.kind == EntryKind::Symlink {
            let siblings = &tree.node(node.parent).children;
            for &other in siblings {
                if other != id && tree.node(other).raw == node.raw {
                    found.push(UnsafeEntry {
                        path: tree.display_path(NodeId::ROOT, other),
                        reason: UnsafeReason::WriteThroughLink,
                    });
                }
            }
        }
    }
    found
}

/// Number of components between the root and `dir`.
fn depth(tree: &Tree, dir: NodeId) -> usize {
    let mut depth = 0;
    let mut cur = dir;
    while cur != NodeId::ROOT {
        depth += 1;
        cur = tree.node(cur).parent;
    }
    depth
}

/// Does a link target, followed from a directory `depth` levels below the root,
/// leave the root? Absolute targets always do.
fn escapes(mut depth: usize, target: &[u8]) -> bool {
    if target.starts_with(b"/") {
        return true;
    }
    for part in target.split(|b| *b == b'/') {
        match part {
            b"" | b"." => {}
            b".." => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return true,
            },
            _ => depth += 1,
        }
    }
    false
}

/// Walks an extracted staging directory without following links.
pub fn verify_staging(root: &Path) -> std::io::Result<Vec<UnsafeEntry>> {
    let mut found = Vec::new();
    // (device, inode) -> (links found inside root, total links, a path)
    let mut inodes: HashMap<(u64, u64), (u64, u64, String)> = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path)?;
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let shown = rel.to_string_lossy().into_owned();
            let kind = meta.file_type();
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_symlink() {
                let target = std::fs::read_link(&path)?;
                let depth = rel.components().count() - 1;
                let outside = target.is_absolute()
                    || target
                        .components()
                        .any(|c| matches!(c, Component::Prefix(_)))
                    || escapes(depth, target.as_os_str().as_encoded_bytes());
                if outside {
                    found.push(UnsafeEntry {
                        path: shown,
                        reason: UnsafeReason::LinkOutside,
                    });
                }
            } else if kind.is_file() {
                if meta.nlink() > 1 {
                    let slot =
                        inodes
                            .entry((meta.dev(), meta.ino()))
                            .or_insert((0, meta.nlink(), shown));
                    slot.0 += 1;
                }
            } else if kind.is_fifo()
                || kind.is_socket()
                || kind.is_block_device()
                || kind.is_char_device()
            {
                found.push(UnsafeEntry {
                    path: shown,
                    reason: UnsafeReason::SpecialFile,
                });
            }
        }
    }
    for (inside, total, path) in inodes.into_values() {
        if inside < total {
            found.push(UnsafeEntry {
                path,
                reason: UnsafeReason::LinkOutside,
            });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::{Cipher, Listing, RawEntry};

    fn entry(path: &str, kind: EntryKind, link: Option<&str>, hardlink: Option<&str>) -> RawEntry {
        RawEntry {
            path: Some(path.as_bytes().to_vec()),
            kind,
            size: Some(1),
            packed: None,
            modified: None,
            encrypted: false,
            cipher: Cipher::None,
            link: link.map(|l| l.as_bytes().to_vec()),
            hardlink: hardlink.map(|l| l.as_bytes().to_vec()),
            method: None,
            crc: None,
            mode: None,
        }
    }

    fn check(entries: Vec<RawEntry>) -> Vec<(String, UnsafeReason)> {
        let tree = Tree::build(
            &Listing {
                info: Default::default(),
                entries,
            },
            "x",
        );
        precheck(&tree)
            .into_iter()
            .map(|u| (u.path, u.reason))
            .collect()
    }

    #[test]
    fn safe_archive_passes() {
        use EntryKind::*;
        let found = check(vec![
            entry("a/b/file.txt", File, None, None),
            entry("a/b/up", Symlink, Some("../file2.txt"), None),
            entry("a/b/self", Symlink, Some("./file.txt"), None),
            entry("a/hard", File, None, Some("a/b/file.txt")),
            entry("name..with..dots", File, None, None),
        ]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn paths_leaving_the_root() {
        use UnsafeReason::*;
        let found = check(vec![
            entry("../../x", EntryKind::File, None, None),
            entry("/etc/x", EntryKind::File, None, None),
            entry("..\\..\\win", EntryKind::File, None, None),
            entry("line\nbreak", EntryKind::File, None, None),
        ]);
        let reasons: Vec<UnsafeReason> = found.iter().map(|f| f.1).collect();
        assert_eq!(
            reasons,
            [
                ParentTraversal,
                AbsolutePath,
                ParentTraversal,
                ControlCharacters
            ]
        );
    }

    #[test]
    fn links_leaving_the_root() {
        use EntryKind::*;
        let found = check(vec![
            entry("a/up2", Symlink, Some("../../x"), None),
            entry("abs", Symlink, Some("/etc"), None),
            entry("hard", File, None, Some("../x")),
            entry("hardabs", File, None, Some("/etc/passwd")),
        ]);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found.iter().all(|f| f.1 == UnsafeReason::LinkOutside));
    }

    #[test]
    fn writes_through_links() {
        use EntryKind::*;
        let found = check(vec![
            entry("link", Symlink, Some("sub"), None),
            entry("link/escaped.txt", File, None, None),
            entry("abslink", Symlink, Some("target"), None),
            entry("abslink", File, None, None),
        ]);
        let through: Vec<&str> = found
            .iter()
            .filter(|f| f.1 == UnsafeReason::WriteThroughLink)
            .map(|f| f.0.as_str())
            .collect();
        assert_eq!(through, ["link", "abslink"]);
    }

    #[test]
    fn staging_with_outgoing_links_and_hard_links() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside.txt");
        std::fs::write(&outside, "x").unwrap();
        let root = dir.path().join("staging");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/ok.txt"), "x").unwrap();
        std::os::unix::fs::symlink("../ok.txt", root.join("sub/fine")).unwrap();
        std::os::unix::fs::symlink("../../outside.txt", root.join("sub/escape")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("absolute")).unwrap();
        std::fs::hard_link(root.join("sub/ok.txt"), root.join("inner_hard")).unwrap();
        std::fs::hard_link(&outside, root.join("outer_hard")).unwrap();

        let found = verify_staging(&root).unwrap();
        let paths: Vec<&str> = found.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["absolute", "outer_hard", "sub/escape"]);
        assert!(found.iter().all(|f| f.reason == UnsafeReason::LinkOutside));
    }
}
