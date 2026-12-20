//! Creating an archive from files and folders on disk.
//!
//! 1. Check the request: the sources exist and have distinct names, the name
//!    is usable, the password suits the format ([`check`]).
//! 2. 7zz writes the archive into a [`Staging`] folder inside the destination
//!    folder. The staging folder is excluded from the archive, should the
//!    destination lie inside a source.
//! 3. The archive is put in place under a free name: never over an existing
//!    file ("Photos 2.zip", as the Finder does).
//!
//! Cancelling kills 7zz, waits for it, then deletes the staging folder: no
//! partial archive is ever left behind. A compressed tarball is written by a
//! pipeline, `7zz a -ttar -so | 7zz a -tgzip -si`, so no intermediate `.tar`
//! touches the disk.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::engine::{CancellationToken, Engine, ListFile, Progress, RunOptions, Status};
use crate::error::{AppError, Result};
use crate::secret::Password;
use crate::staging::{Journal, Staging};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Zip,
    SevenZip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZip => "7z",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::TarBz2 => "tar.bz2",
            Format::TarXz => "tar.xz",
        }
    }

    /// ZIP and 7z encrypt (AES-256); TAR has no encryption at all.
    pub fn encrypts(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZip)
    }

    /// ZIP, 7z and TAR can take more files later ([`crate::update`]); a
    /// compressed tarball would have to be rewritten whole.
    pub fn updatable(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZip | Format::Tar)
    }

    /// The compressor wrapped around a tarball, as 7zz names it.
    fn compressor(self) -> Option<&'static str> {
        match self {
            Format::TarGz => Some("gzip"),
            Format::TarBz2 => Some("bzip2"),
            Format::TarXz => Some("xz"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Store,
    Fast,
    Normal,
    Maximum,
}

impl Level {
    fn switch(self) -> &'static str {
        match self {
            Level::Store => "-mx0",
            Level::Fast => "-mx1",
            Level::Normal => "-mx5",
            Level::Maximum => "-mx9",
        }
    }
}

pub struct Request<'a> {
    /// Files and folders, stored under their own names at the archive's root.
    pub sources: &'a [PathBuf],
    /// Where the archive goes.
    pub folder: &'a Path,
    /// Without the extension, which the format adds.
    pub name: &'a str,
    pub format: Format,
    pub level: Level,
    pub password: Option<&'a Password>,
    /// 7z only: the list of names is encrypted too (`-mhe=on`).
    pub hide_names: bool,
    /// Leave out what only macOS uses ([`crate::names::is_mac_extra`]):
    /// `.DS_Store`, `._name` and `__MACOSX`.
    pub exclude_mac: bool,
}

#[derive(Debug)]
pub struct Created {
    pub path: PathBuf,
    pub size: u64,
}

/// The name the creation form proposes: the item's own name for one item,
/// as the Finder does ("report.pdf" → "report.pdf.zip"), else "Archive".
pub fn suggested_name(sources: &[PathBuf]) -> String {
    match sources {
        [one] => one
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Archive".into()),
        _ => "Archive".into(),
    }
}

/// Everything that can be refused before 7zz runs.
pub fn check(request: &Request) -> Result<()> {
    let name = request.name;
    if name.trim().is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\0'])
        || name.len() + request.format.extension().len() + 1 > 255
    {
        return Err(AppError::io("archive name", "not a usable file name"));
    }
    if let Some(password) = request.password {
        password.validate()?;
        if !request.format.encrypts() {
            return Err(AppError::InvalidPassword);
        }
        if request.format == Format::Zip && !password.usable_for_zip() {
            return Err(AppError::InvalidPassword);
        }
    }
    // empty: a new archive to fill later, so one that can take files
    if request.sources.is_empty() && !request.format.updatable() {
        return Err(AppError::io("sources", "nothing to archive"));
    }
    let mut names = std::collections::HashSet::new();
    for source in request.sources {
        fs::symlink_metadata(source).map_err(|_| AppError::SourcesUnreadable {
            names: vec![display_name(source)],
        })?;
        let Some(name) = source.file_name() else {
            return Err(AppError::io("sources", "a source has no name"));
        };
        // they would land on the same path inside the archive
        if !names.insert(name.to_owned()) {
            return Err(AppError::io(
                "sources",
                format!("two items are named “{}”", name.to_string_lossy()),
            ));
        }
    }
    Ok(())
}

/// Writes the archive. `progress` receives percentages and the name (never
/// the path) of the file being added.
pub async fn create(
    engine: &Engine,
    request: &Request<'_>,
    journal: &Journal,
    progress: &mut (dyn FnMut(Progress) + Send),
    cancel: &CancellationToken,
) -> Result<Created> {
    check(request)?;
    let io = |e: io::Error| AppError::io("create", e);
    let staging = Staging::create(request.folder, journal).map_err(io)?;
    let file_name = format!("{}.{}", request.name, request.format.extension());
    let out = staging.path().join(&file_name);

    let list = engine.list_file(request.sources.iter().map(|p| p.as_os_str().as_bytes()))?;
    let mut common: Vec<OsString> = ["-bso0", "-bse2", "-snl", "-ssp", "-spd", "-scsUTF-8"]
        .map(OsString::from)
        .to_vec();
    // the archive being written is never part of itself
    if let Some(own) = staging.path().file_name() {
        let mut exclude = OsString::from("-xr!");
        exclude.push(own);
        common.push(exclude);
    }
    // kept until 7zz is done
    let mut apple_double = None;
    if request.exclude_mac {
        apple_double = mac_exclusions(engine, request.sources, cancel, &mut common)?;
    }

    // names only: the UI never sees a path
    let mut on_progress = |mut p: Progress| {
        p.current = p.current.as_deref().map(|c| display_name(Path::new(c)));
        progress(p);
    };
    let output = match request.format.compressor() {
        None => {
            let mut args: Vec<OsString> = vec!["a".into(), "-bsp1".into()];
            args.extend(common);
            args.push(format!("-t{}", type_switch(request.format)).into());
            if request.format != Format::Tar {
                args.push(request.level.switch().into());
            }
            if request.format == Format::Zip {
                // UTF-8 names, flagged as such: read alike by every unzip
                args.push("-mcu=on".into());
            }
            if request.password.is_some() {
                args.push("-p".into());
                match request.format {
                    Format::Zip => args.push("-mem=AES256".into()),
                    Format::SevenZip if request.hide_names => args.push("-mhe=on".into()),
                    _ => {}
                }
            }
            args.push(out.clone().into());
            args.push(list.include_arg());
            engine
                .run(
                    &args,
                    RunOptions {
                        password: request.password,
                        progress: Some(&mut on_progress),
                        cancel: Some(cancel),
                        ..RunOptions::default()
                    },
                )
                .await?
        }
        Some(compressor) => {
            let mut tar: Vec<OsString> = vec!["a".into(), "-bsp2".into()];
            tar.extend(common);
            tar.extend(["-ttar", "-so", "-an"].map(OsString::from));
            tar.push(list.include_arg());
            let mut inner = OsString::from("-si");
            inner.push(format!("{}.tar", request.name));
            let args: Vec<OsString> = vec![
                "a".into(),
                "-bso0".into(),
                "-bse2".into(),
                "-bsp0".into(),
                format!("-t{compressor}").into(),
                request.level.switch().into(),
                inner,
                out.clone().into(),
            ];
            engine
                .run(
                    &args,
                    RunOptions {
                        produced_by: Some(&tar),
                        progress: Some(&mut on_progress),
                        cancel: Some(cancel),
                        ..RunOptions::default()
                    },
                )
                .await?
        }
    };
    drop(list);
    drop(apple_double);
    match output.status {
        Status::Ok => {}
        // an unreadable source: the archive would lack it
        Status::Warning(_) => {
            return Err(AppError::SourcesUnreadable {
                names: unreadable(&output.stderr, &output.upstream_stderr),
            });
        }
        Status::Failed(error) => return Err(error),
        Status::NeedsPassword => {
            return Err(AppError::Engine {
                code: output.code,
                detail: "asked for a password".into(),
            });
        }
    }
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }

    let path = place(&out, request.folder, request.name, request.format).map_err(io)?;
    let size = fs::metadata(&path).map_err(io)?.len();
    drop(staging);
    Ok(Created { path, size })
}

/// Adds the switches that leave out what only macOS uses. `-spd` takes
/// `-xr!._*` literally: the AppleDouble files are named one by one instead, in
/// the list file returned, which must live until 7zz is done.
pub(crate) fn mac_exclusions(
    engine: &Engine,
    sources: &[PathBuf],
    cancel: &CancellationToken,
    args: &mut Vec<OsString>,
) -> Result<Option<ListFile>> {
    args.extend(["-xr!.DS_Store", "-xr!__MACOSX"].map(OsString::from));
    let names = apple_double_names(sources, cancel)?;
    if names.is_empty() {
        return Ok(None);
    }
    let file = engine.list_file(names.iter().map(|n| n.as_bytes()))?;
    args.push(file.exclude_recursive_arg());
    Ok(Some(file))
}

/// The distinct `._name` files found under the sources, links not followed.
fn apple_double_names(
    sources: &[PathBuf],
    cancel: &CancellationToken,
) -> Result<std::collections::BTreeSet<OsString>> {
    let mut names = std::collections::BTreeSet::new();
    // `.DS_Store` and `__MACOSX` have their own literal exclusions
    let mut note = |path: &Path| {
        if let Some(name) = path.file_name() {
            let text = name.to_string_lossy();
            if text.starts_with("._") && crate::names::is_mac_extra(&text, false) {
                names.insert(name.to_owned());
            }
        }
    };
    let mut folders = Vec::new();
    for source in sources {
        match fs::symlink_metadata(source) {
            Ok(meta) if meta.is_dir() => folders.push(source.clone()),
            Ok(_) => note(source),
            // 7zz reports it, by name
            Err(_) => {}
        }
    }
    while let Some(folder) = folders.pop() {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        // an unreadable folder: 7zz reports it, by name
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            let path = entry.path();
            if is_dir {
                if entry.file_name() != "__MACOSX" {
                    folders.push(path);
                }
            } else {
                note(&path);
            }
        }
    }
    Ok(names)
}

fn type_switch(format: Format) -> &'static str {
    match format {
        Format::Zip => "zip",
        Format::SevenZip => "7z",
        _ => "tar",
    }
}

/// Moves the finished archive next to the sources' kin, under the first free
/// name: "Photos.zip", "Photos 2.zip"… A hard link claims the name atomically
/// (it fails if the name is taken); volumes without hard links (FAT, exFAT)
/// fall back to a check, then a rename.
fn place(out: &Path, folder: &Path, name: &str, format: Format) -> io::Result<PathBuf> {
    let ext = format.extension();
    for n in 1u32.. {
        let candidate = match n {
            1 => folder.join(format!("{name}.{ext}")),
            n => folder.join(format!("{name} {n}.{ext}")),
        };
        match fs::hard_link(out, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                if fs::symlink_metadata(&candidate).is_ok() {
                    continue;
                }
                fs::rename(out, &candidate)?;
                return Ok(candidate);
            }
        }
    }
    unreachable!("a free name exists")
}

pub(crate) fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// The files 7zz could not read, from its scan warnings
/// (`/path/file : errno=13 : Permission denied`): names only.
pub(crate) fn unreadable(stderr: &str, upstream: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in stderr.lines().chain(upstream.lines()) {
        if let Some((path, _)) = line.trim().split_once(" : errno=") {
            let name = display_name(Path::new(path));
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_finder_like_names() {
        assert_eq!(
            suggested_name(&[PathBuf::from("/a/report.pdf")]),
            "report.pdf"
        );
        assert_eq!(suggested_name(&[PathBuf::from("/a/Photos")]), "Photos");
        assert_eq!(
            suggested_name(&[PathBuf::from("/a/x"), PathBuf::from("/a/y")]),
            "Archive"
        );
    }

    #[test]
    fn reads_scan_warnings() {
        let stderr = "WARNING: errno=2 : No such file or directory\n/tmp/src/missing.txt\n\n\
                      Scan WARNINGS for files and folders:\n\n\
                      /tmp/src/missing.txt : errno=2 : No such file or directory\n\
                      /tmp/src/Été/secret : errno=13 : Permission denied\n";
        assert_eq!(unreadable(stderr, ""), ["missing.txt", "secret"]);
    }

    #[test]
    fn refuses_what_cannot_work() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("a.txt");
        fs::write(&source, "a").unwrap();
        let sources = [source.clone()];
        let zip_password = Password::new("café".into()).unwrap();
        let ok = Password::new("sesame".into()).unwrap();
        let request = |name, format, password| Request {
            sources: &sources,
            folder: dir.path(),
            name,
            format,
            level: Level::Normal,
            password,
            hide_names: true,
            exclude_mac: true,
        };
        assert!(check(&request("a", Format::Zip, Some(&ok))).is_ok());
        assert_eq!(
            check(&request("a", Format::Zip, Some(&zip_password))),
            Err(AppError::InvalidPassword)
        );
        assert!(check(&request("a", Format::SevenZip, Some(&zip_password))).is_ok());
        assert_eq!(
            check(&request("a", Format::TarGz, Some(&ok))),
            Err(AppError::InvalidPassword)
        );
        for bad in ["", "  ", "a/b", ".."] {
            assert!(check(&request(bad, Format::Zip, None)).is_err(), "{bad:?}");
        }
        let twice = [source.clone(), dir.path().join("sub/a.txt")];
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub/a.txt"), "b").unwrap();
        let request = Request {
            sources: &twice,
            ..request("a", Format::Zip, None)
        };
        assert!(matches!(check(&request), Err(AppError::Io { .. })));
    }
}
