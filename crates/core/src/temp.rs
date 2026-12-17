//! The private temporary folder: list files for 7zz now, opened entries later.
//!
//! It lives in the per-user temporary directory (`$TMPDIR` on macOS, already
//! private to the user), is created with mode 0700, and is emptied when the app
//! starts (cleaning up after a crash) and when it quits.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct PrivateTemp {
    root: PathBuf,
}

impl PrivateTemp {
    /// Create the folder, or empty it if a previous run left anything behind.
    /// Whatever sits at `root` and is not a plain directory (a symlink planted by
    /// someone else, a file) is removed, never followed.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        match fs::symlink_metadata(&root) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => fs::remove_file(&root)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        fs::create_dir_all(&root)?;
        restrict(&root)?;
        let temp = PrivateTemp { root };
        temp.purge()?;
        Ok(temp)
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    /// A subfolder, created on demand (e.g. `scratch` for 7zz list files).
    pub fn dir(&self, name: &str) -> io::Result<PathBuf> {
        let dir = self.root.join(name);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Delete everything inside, keep the folder itself.
    pub fn purge(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            // `file_type` does not follow links: a link is removed, not its target
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

#[cfg(unix)]
fn restrict(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn restrict(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn created_private_and_emptied_at_open() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("app");
        let temp = PrivateTemp::open(&root).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&root).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        // what a crashed run would leave behind
        fs::write(temp.dir("scratch").unwrap().join("list.txt"), "a").unwrap();
        fs::write(root.join("opened.pdf"), "b").unwrap();
        drop(temp);

        let temp = PrivateTemp::open(&root).unwrap();
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_removed_not_followed() {
        let base = tempfile::tempdir().unwrap();
        let outside = base.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep.txt"), "keep").unwrap();

        // a link inside the folder
        let root = base.path().join("app");
        let temp = PrivateTemp::open(&root).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        temp.purge().unwrap();
        assert!(outside.join("keep.txt").exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);

        // the folder itself replaced by a link
        fs::remove_dir(&root).unwrap();
        std::os::unix::fs::symlink(&outside, &root).unwrap();
        let temp = PrivateTemp::open(&root).unwrap();
        assert!(fs::symlink_metadata(temp.path()).unwrap().is_dir());
        assert!(outside.join("keep.txt").exists());
    }
}
