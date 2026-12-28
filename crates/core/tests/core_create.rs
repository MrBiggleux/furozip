//! Creation against the real 7zz: every format round-trips accented names and
//! bytes, Finder files are left out, passwords protect what they should, the
//! archive never lands over an existing file, and cancelling leaves nothing.

mod common;

use std::path::{Path, PathBuf};

use common::{Input, Sandbox, run, tree, tree_raw};
use furozip_core::AppError;
use furozip_core::archive::{Archive, Opened};
use furozip_core::create::{Format, Level, Request, check, create};
use furozip_core::engine::{CancellationToken, Engine, Progress};
use furozip_core::secret::Password;
use furozip_core::staging::Journal;

const NFC: &str = "\u{e9}t\u{e9}"; // "été", precomposed
const NFD: &str = "e\u{301}te\u{301}"; // "été", decomposed, as old HFS+ wrote it

fn engine(sb: &Sandbox) -> Engine {
    let scratch = sb.root.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    Engine::new(common::seven_zip(), scratch)
}

fn journal(sb: &Sandbox) -> Journal {
    Journal::new(sb.root.join("journal.txt"))
}

/// `<root>/files/Photos/…` and `<root>/files/notes.txt`.
fn sources(sb: &Sandbox) -> Vec<PathBuf> {
    let files = sb.root.join("files");
    let photos = files.join("Photos");
    std::fs::create_dir_all(photos.join(NFC)).unwrap();
    std::fs::create_dir_all(photos.join("__MACOSX")).unwrap();
    std::fs::write(photos.join(format!("{NFC}/{NFD}.txt")), "accents").unwrap();
    std::fs::write(photos.join("a*b?.txt"), "wildcards").unwrap();
    std::fs::write(photos.join("big.bin"), common::noise(200_000, 7)).unwrap();
    std::fs::write(photos.join(".DS_Store"), "finder").unwrap();
    // AppleDouble, as a FAT or exFAT disk keeps big.bin's extended attributes
    std::fs::write(photos.join("._big.bin"), "attributes").unwrap();
    std::fs::write(photos.join("__MACOSX/._big.bin"), "resource fork").unwrap();
    std::os::unix::fs::symlink("big.bin", photos.join("link")).unwrap();
    std::fs::write(files.join("notes.txt"), "notes").unwrap();
    vec![photos, files.join("notes.txt")]
}

fn request<'a>(sb: &'a Sandbox, sources: &'a [PathBuf], format: Format) -> Request<'a> {
    Request {
        sources,
        // a test leaks one small path per request: simpler than threading a lifetime
        folder: Box::leak(sb.input().into_boxed_path()),
        name: "Photos",
        format,
        level: Level::Normal,
        password: None,
        hide_names: false,
        exclude_mac: true,
    }
}

async fn make(sb: &Sandbox, request: &Request<'_>) -> Result<PathBuf, AppError> {
    let mut seen = Vec::new();
    let mut progress = |p: Progress| seen.push(p);
    let created = create(
        &engine(sb),
        request,
        &journal(sb),
        &mut progress,
        &CancellationToken::new(),
    )
    .await?;
    assert_eq!(
        created.size,
        std::fs::metadata(&created.path).unwrap().len()
    );
    // names only, never a path
    assert!(
        seen.iter()
            .filter_map(|p| p.current.as_deref())
            .all(|c| !c.contains('/')),
        "{seen:?}"
    );
    Ok(created.path)
}

/// Extracts with 7zz itself (two passes for a compressed tarball).
fn extract_with_7zz(archive: &Path, into: &Path, password: Option<&str>) {
    let input = password.map_or(Input::Closed, Input::Password);
    let out = format!("-o{}", into.display());
    run(
        into.parent().unwrap(),
        ["x", "-bsp0", &out, &archive.to_string_lossy()],
        input,
    )
    .assert_code(0);
    let name = archive.file_name().unwrap().to_string_lossy();
    if name.ends_with(".tar.gz") || name.ends_with(".tar.bz2") || name.ends_with(".tar.xz") {
        let tar = into.join("Photos.tar");
        run(into, ["x", "-bsp0", "Photos.tar"], Input::Closed).assert_code(0);
        std::fs::remove_file(tar).unwrap();
    }
}

#[tokio::test]
async fn every_format_round_trips_names_bytes_and_links() {
    for format in [
        Format::Zip,
        Format::SevenZip,
        Format::Tar,
        Format::TarGz,
        Format::TarBz2,
        Format::TarXz,
    ] {
        let sb = Sandbox::new();
        let sources = sources(&sb);
        let path = make(&sb, &request(&sb, &sources, format)).await.unwrap();
        assert_eq!(
            path,
            sb.input().join(format!("Photos.{}", format.extension()))
        );
        // nothing left beside it: no staging folder, no partial file
        assert_eq!(
            tree(&sb.input()),
            [format!("Photos.{}", format.extension())]
        );

        let out = sb.root.join("out");
        std::fs::create_dir_all(&out).unwrap();
        extract_with_7zz(&path, &out, None);
        let mut expected: Vec<Vec<u8>> = vec![
            format!("Photos/{NFC}/{NFD}.txt").into_bytes(),
            b"Photos/a*b?.txt".to_vec(),
            b"Photos/big.bin".to_vec(),
            b"Photos/link".to_vec(),
            b"notes.txt".to_vec(),
        ];
        expected.sort();
        assert_eq!(tree_raw(&out), expected, "{format:?}: names byte for byte");
        assert_eq!(
            std::fs::read(out.join("Photos/big.bin")).unwrap(),
            common::noise(200_000, 7),
            "{format:?}"
        );
        assert_eq!(
            std::fs::read_link(out.join("Photos/link")).unwrap(),
            Path::new("big.bin"),
            "{format:?}: the link is kept as a link"
        );
    }
}

#[tokio::test]
async fn finder_files_stay_when_asked() {
    let sb = Sandbox::new();
    let sources = sources(&sb);
    let request = Request {
        exclude_mac: false,
        ..request(&sb, &sources, Format::Zip)
    };
    let path = make(&sb, &request).await.unwrap();
    let out = sb.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    extract_with_7zz(&path, &out, None);
    let all = tree(&out);
    assert!(all.contains(&"Photos/.DS_Store".to_owned()), "{all:?}");
    assert!(all.contains(&"Photos/._big.bin".to_owned()), "{all:?}");
    assert!(
        all.contains(&"Photos/__MACOSX/._big.bin".to_owned()),
        "{all:?}"
    );
}

#[tokio::test]
async fn passwords_protect_content_and_names() {
    let sb = Sandbox::new();
    let sources = sources(&sb);
    let password = Password::new("correct horse".into()).unwrap();

    // 7z with hidden names: nothing to see without the password
    let hidden = Request {
        password: Some(&password),
        hide_names: true,
        ..request(&sb, &sources, Format::SevenZip)
    };
    let path = make(&sb, &hidden).await.unwrap();
    let opened = Archive::open(&engine(&sb), &path, None, None)
        .await
        .unwrap();
    assert!(matches!(opened, Opened::Locked));
    let again = Password::new("correct horse".into()).unwrap();
    let Opened::Open(archive) = Archive::open(&engine(&sb), &path, Some(&again), None)
        .await
        .unwrap()
    else {
        panic!("still locked with the password");
    };
    let summary = archive.summary();
    assert!(summary.names_hidden && summary.content_encrypted);

    // ZIP: AES-256, names visible
    let zip = Request {
        password: Some(&password),
        ..request(&sb, &sources, Format::Zip)
    };
    let path = make(&sb, &zip).await.unwrap();
    let listing = run(
        &sb.root,
        ["l", "-slt", &path.to_string_lossy()],
        Input::Closed,
    )
    .assert_code(0);
    assert!(
        listing
            .slt("Method")
            .iter()
            .any(|m| m.starts_with("AES-256"))
    );
    let out = sb.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    extract_with_7zz(&path, &out, Some("correct horse"));
    assert_eq!(std::fs::read(out.join("notes.txt")).unwrap(), b"notes");
}

#[tokio::test]
async fn never_lands_over_an_existing_file() {
    let sb = Sandbox::new();
    let sources = sources(&sb);
    std::fs::write(sb.input().join("Photos.tar.gz"), "already here").unwrap();
    let first = make(&sb, &request(&sb, &sources, Format::TarGz))
        .await
        .unwrap();
    let second = make(&sb, &request(&sb, &sources, Format::TarGz))
        .await
        .unwrap();
    assert_eq!(first, sb.input().join("Photos 2.tar.gz"));
    assert_eq!(second, sb.input().join("Photos 3.tar.gz"));
    assert_eq!(
        std::fs::read(sb.input().join("Photos.tar.gz")).unwrap(),
        b"already here"
    );
}

#[tokio::test]
async fn an_archive_saved_inside_its_source_does_not_contain_itself() {
    let sb = Sandbox::new();
    let sources = sources(&sb);
    let request = Request {
        folder: &sources[0],
        ..request(&sb, &sources, Format::Zip)
    };
    let path = make(&sb, &request).await.unwrap();
    assert_eq!(path, sources[0].join("Photos.zip"));
    let listing = run(
        &sb.root,
        ["l", "-slt", &path.to_string_lossy()],
        Input::Closed,
    )
    .assert_code(0);
    let paths = listing.slt("Path");
    assert!(
        paths
            .iter()
            .all(|p| !p.contains(".furozip-") && !p.ends_with("Photos.zip")
                || p == &path.to_string_lossy()),
        "{paths:?}"
    );
}

#[tokio::test]
async fn cancelling_leaves_nothing() {
    for format in [Format::SevenZip, Format::TarXz] {
        let sb = Sandbox::new();
        let big = sb.root.join("files/big.bin");
        std::fs::create_dir_all(big.parent().unwrap()).unwrap();
        std::fs::write(&big, common::noise(64 << 20, 3)).unwrap();
        let sources = vec![big];
        let request = Request {
            level: Level::Maximum,
            ..request(&sb, &sources, format)
        };
        let cancel = CancellationToken::new();
        // by time, not by percentage: a multithreaded xz reads the whole
        // tarball at once, so the tar side reports nothing in between
        let trigger = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            trigger.cancel();
        });
        let mut progress = |_: Progress| {};
        let journal = journal(&sb);
        let result = create(&engine(&sb), &request, &journal, &mut progress, &cancel).await;
        assert_eq!(result.unwrap_err(), AppError::Cancelled, "{format:?}");
        assert!(
            tree(&sb.input()).is_empty(),
            "{format:?}: {:?}",
            tree(&sb.input())
        );
        assert!(
            std::fs::read_dir(sb.input()).unwrap().next().is_none(),
            "{format:?}: no staging folder left"
        );
    }
}

#[tokio::test]
async fn unreadable_sources_are_named_and_nothing_is_written() {
    let sb = Sandbox::new();
    let sources = sources(&sb);
    let secret = sources[0].join("secret.txt");
    std::fs::write(&secret, "private").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&secret).is_ok() {
        eprintln!("skipped: running as root, every file is readable");
        return;
    }
    for format in [Format::Zip, Format::TarGz] {
        let error = make(&sb, &request(&sb, &sources, format))
            .await
            .unwrap_err();
        assert_eq!(
            error,
            AppError::SourcesUnreadable {
                names: vec!["secret.txt".into()]
            },
            "{format:?}"
        );
        assert!(tree(&sb.input()).is_empty(), "{format:?}");
    }
}

#[test]
fn a_missing_source_is_refused_before_anything_runs() {
    let sb = Sandbox::new();
    let sources = vec![sb.root.join("gone.txt")];
    assert_eq!(
        check(&request(&sb, &sources, Format::Zip)),
        Err(AppError::SourcesUnreadable {
            names: vec!["gone.txt".into()]
        })
    );
}

/// An empty archive, to fill later: only in a format that can take files.
#[tokio::test]
async fn an_empty_archive_opens_with_nothing_in_it() {
    let sb = Sandbox::new();
    for format in [Format::Zip, Format::SevenZip, Format::Tar] {
        let path = make(&sb, &request(&sb, &[], format)).await.unwrap();
        let opened = Archive::open(&engine(&sb), &path, None, None)
            .await
            .unwrap();
        let Opened::Open(archive) = opened else {
            panic!("{format:?} locked");
        };
        assert_eq!(
            archive.tree.entries().iter().flatten().count(),
            0,
            "{format:?}"
        );
    }
    assert!(matches!(
        check(&request(&sb, &[], Format::TarGz)),
        Err(AppError::Io { .. })
    ));
}
