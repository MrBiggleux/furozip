//! Staging directories: where 7zz writes before anything reaches the
//! destination.
//!
//! A staging directory is a hidden `.furozip-XXXXXX` folder created *inside*
//! the destination, so it sits on the same volume and moving its content out is
//! a cheap rename. It is deleted when its [`Staging`] guard is dropped, whatever
//! happened (success, error, cancellation).
//!
//! A crash skips the guard, so every staging path is also written to a
//! [`Journal`] kept outside the private temporary folder. [`Journal::sweep`]
//! deletes whatever a previous run left behind, at startup and at quit.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Every staging directory name starts with this. The sweep deletes nothing else.
pub const PREFIX: &str = ".furozip-";

/// The list of staging directories in use, one absolute path per line.
#[derive(Debug)]
pub struct Journal {
    file: PathBuf,
    lock: Mutex<()>,
}

impl Journal {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Journal {
            file: file.into(),
            lock: Mutex::new(()),
        }
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read(&self) -> Vec<PathBuf> {
        match fs::read(&self.file) {
            Ok(bytes) => bytes
                .split(|b| *b == b'\n')
                .filter(|line| !line.is_empty())
                .map(|line| PathBuf::from(OsStr::from_bytes(line)))
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn write(&self, paths: &[PathBuf]) -> io::Result<()> {
        if paths.is_empty() {
            return match fs::remove_file(&self.file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut bytes = Vec::new();
        for path in paths {
            bytes.extend_from_slice(path.as_os_str().as_bytes());
            bytes.push(b'\n');
        }
        let partial = self.file.with_extension("partial");
        fs::write(&partial, bytes)?;
        fs::rename(partial, &self.file)
    }

    fn add(&self, path: &Path) -> io::Result<()> {
        if path.as_os_str().as_bytes().contains(&b'\n') {
            return Err(io::Error::other(
                "a destination with a line break in its path",
            ));
        }
        let _guard = self.guard();
        let mut paths = self.read();
        paths.push(path.to_path_buf());
        self.write(&paths)
    }

    fn remove(&self, path: &Path) {
        let _guard = self.guard();
        let mut paths = self.read();
        paths.retain(|p| p != path);
        if let Err(e) = self.write(&paths) {
            eprintln!("staging journal not updated: {e}");
        }
    }

    /// Deletes every staging directory still listed, then empties the journal.
    /// Only folders named `.furozip-…` are touched, and links are never followed.
    pub fn sweep(&self) -> io::Result<()> {
        let _guard = self.guard();
        for path in self.read() {
            let named_ours = path
                .file_name()
                .is_some_and(|n| n.as_bytes().starts_with(PREFIX.as_bytes()));
            let is_dir = fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir());
            if named_ours && is_dir {
                force_remove(&path)?;
            }
        }
        self.write(&[])
    }
}

/// A staging directory, deleted (and unlisted) on drop.
#[derive(Debug)]
pub struct Staging<'j> {
    path: PathBuf,
    journal: &'j Journal,
}

impl<'j> Staging<'j> {
    /// Creates `.furozip-XXXXXX` (mode 0700) inside `parent` and lists it.
    pub fn create(parent: &Path, journal: &'j Journal) -> io::Result<Self> {
        let path = tempfile::Builder::new()
            .prefix(PREFIX)
            .tempdir_in(parent)?
            .keep();
        if let Err(e) = journal.add(&path) {
            let _ = force_remove(&path);
            return Err(e);
        }
        Ok(Staging { path, journal })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Staging<'_> {
    fn drop(&mut self) {
        if let Err(e) = force_remove(&self.path) {
            // left listed: the next sweep tries again
            eprintln!("staging folder not removed: {e}");
            return;
        }
        self.journal.remove(&self.path);
    }
}

/// Removes a file or a whole tree without following links, even when the
/// archive stored folders without write or search permission.
pub fn force_remove(path: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if meta.is_dir() {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        for entry in fs::read_dir(path)? {
            force_remove(&entry?.path())?;
        }
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_staging_is_removed_and_unlisted() {
        let base = tempfile::tempdir().unwrap();
        let journal = Journal::new(base.path().join("state/staging.txt"));
        let dest = base.path().join("dest");
        fs::create_dir(&dest).unwrap();

        let staging = Staging::create(&dest, &journal).unwrap();
        let path = staging.path().to_path_buf();
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(PREFIX)
        );
        assert_eq!(journal.read(), std::slice::from_ref(&path));
        // what 7zz may restore from a tar: a folder nobody may enter
        fs::create_dir_all(path.join("locked/inner")).unwrap();
        fs::write(path.join("locked/inner/f"), "x").unwrap();
        fs::set_permissions(path.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();

        drop(staging);
        assert!(!path.exists());
        assert!(journal.read().is_empty());
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    }

    #[test]
    fn sweep_removes_leftovers_and_nothing_else() {
        let base = tempfile::tempdir().unwrap();
        let journal = Journal::new(base.path().join("staging.txt"));
        let dest = base.path().join("dest");
        fs::create_dir(&dest).unwrap();

        // a crash: the guard never ran
        let crashed = Staging::create(&dest, &journal).unwrap();
        fs::write(crashed.path().join("partial.bin"), "half").unwrap();
        let left = crashed.path().to_path_buf();
        std::mem::forget(crashed);

        // entries the sweep must not touch, even if someone edits the journal
        let precious = dest.join("precious");
        fs::create_dir(&precious).unwrap();
        let link = dest.join(".furozip-link");
        std::os::unix::fs::symlink(&precious, &link).unwrap();
        journal.add(&precious).unwrap();
        journal.add(&link).unwrap();

        journal.sweep().unwrap();
        assert!(!left.exists());
        assert!(precious.exists());
        assert!(fs::symlink_metadata(&link).is_ok());
        assert!(journal.read().is_empty());
    }
}
