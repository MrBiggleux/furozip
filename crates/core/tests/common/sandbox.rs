//! An isolated temporary directory laid out so that any write escaping the
//! extraction destination lands somewhere we can see it:
//!
//! ```text
//! <root>/in/            archives under test
//! <root>/work/dest/     extraction destination (two levels deep, so ../../ hits <root>)
//! <root>/outside/       pre-existing files a hostile archive may target
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use tempfile::TempDir;

pub struct Sandbox {
    _dir: TempDir,
    pub root: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    kind: char,
    len: u64,
    modified: Option<SystemTime>,
    link: Option<PathBuf>,
}

impl Sandbox {
    pub fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("furozip-test-")
            .tempdir()
            .unwrap();
        // canonicalize: on macOS the temp dir lives under /var -> /private/var
        let root = dir.path().canonicalize().unwrap();
        for sub in ["in", "work/dest", "outside"] {
            std::fs::create_dir_all(root.join(sub)).unwrap();
        }
        std::fs::write(root.join("outside/target.txt"), b"original").unwrap();
        Sandbox { _dir: dir, root }
    }

    pub fn input(&self) -> PathBuf {
        self.root.join("in")
    }
    pub fn dest(&self) -> PathBuf {
        self.root.join("work/dest")
    }
    pub fn target(&self) -> PathBuf {
        self.root.join("outside/target.txt")
    }

    /// Recreates an empty destination.
    pub fn reset_dest(&self) {
        let _ = std::fs::remove_dir_all(self.dest());
        std::fs::create_dir_all(self.dest()).unwrap();
    }

    /// Every path under the root except the destination and the inputs,
    /// with enough metadata to notice any write.
    pub fn outside_dest(&self) -> BTreeMap<PathBuf, Entry> {
        let mut out = BTreeMap::new();
        self.walk(&self.root, &mut out);
        out
    }

    fn walk(&self, dir: &Path, out: &mut BTreeMap<PathBuf, Entry>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path == self.dest() || path == self.input() {
                continue;
            }
            let meta = std::fs::symlink_metadata(&path).unwrap();
            let kind = if meta.is_symlink() {
                'l'
            } else if meta.is_dir() {
                'd'
            } else {
                'f'
            };
            out.insert(
                path.clone(),
                Entry {
                    kind,
                    // directories: their mtime changes whenever dest is reset; content is what matters
                    len: if kind == 'd' { 0 } else { meta.len() },
                    modified: if kind == 'f' {
                        meta.modified().ok()
                    } else {
                        None
                    },
                    link: std::fs::read_link(&path).ok(),
                },
            );
            if kind == 'd' {
                self.walk(&path, out);
            }
        }
    }

    /// Fails if anything outside the destination appeared or changed since `before`.
    #[track_caller]
    pub fn assert_nothing_escaped(&self, before: &BTreeMap<PathBuf, Entry>) {
        let after = self.outside_dest();
        assert_eq!(&after, before, "a write escaped the destination");
        assert_eq!(std::fs::read(self.target()).unwrap(), b"original");
    }

    /// Fails if any symlink inside the destination resolves outside of it.
    #[track_caller]
    pub fn assert_links_stay_inside(&self) {
        let dest = self.dest();
        for rel in super::tree(&dest) {
            let path = dest.join(&rel);
            if let Ok(target) = std::fs::read_link(&path) {
                let resolved = lexical_join(path.parent().unwrap(), &target);
                assert!(
                    resolved.starts_with(&dest),
                    "symlink {rel} -> {} escapes the destination",
                    target.display()
                );
            }
        }
    }
}

/// Joins and normalises `.` / `..` without touching the filesystem.
pub fn lexical_join(base: &Path, rel: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = if rel.is_absolute() {
        PathBuf::from("/")
    } else {
        base.to_path_buf()
    };
    for part in rel.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(p) => out.push(p),
            Component::RootDir | Component::Prefix(_) | Component::CurDir => {}
        }
    }
    out
}
