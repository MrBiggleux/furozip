//! The core library against the real 7zz: opening, locking, compressed
//! tarballs, legacy names, link targets, safety, progress and cancellation.

mod common;

use std::time::{Duration, Instant};

use common::tar::TarEntry;
use common::zip::ZipEntry;
use common::{Input, Sandbox, run};
use furozip_core::archive::{Access, Archive, Encryption, Opened};
use furozip_core::engine::{CancellationToken, Engine, Progress, RunOptions, Status};
use furozip_core::safety::UnsafeReason;
use furozip_core::secret::Password;
use furozip_core::tree::{MacFiles, NodeId, Sort};
use furozip_core::{AppError, listing::EntryKind};

const PASSWORD: &str = "correct horse ⚡";

fn engine(sb: &Sandbox) -> Engine {
    let scratch = sb.root.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    Engine::new(common::seven_zip(), scratch)
}

fn source(sb: &Sandbox) {
    for (path, data) in [
        ("src/a.txt", "a"),
        ("src/dir/été.txt", "bb"),
        ("src/dir/file10.txt", "c"),
        ("src/dir/file2.txt", "d"),
    ] {
        let path = sb.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }
}

fn password() -> Password {
    Password::new(PASSWORD.into()).unwrap()
}

async fn open(
    sb: &Sandbox,
    name: &str,
    password: Option<&Password>,
) -> furozip_core::Result<Opened> {
    Archive::open(&engine(sb), &sb.input().join(name), password, None).await
}

fn opened(result: furozip_core::Result<Opened>) -> Box<Archive> {
    match result {
        Ok(Opened::Open(archive)) => archive,
        Ok(Opened::Locked) => panic!("unexpectedly locked"),
        Err(e) => panic!("open failed: {e:?}"),
    }
}

/// Names of a folder, sorted by name, as the UI would show them.
fn names(archive: &Archive, dir: NodeId) -> Vec<String> {
    let ids = archive
        .tree
        .list(dir, Sort::default(), None, MacFiles::Hide);
    archive
        .tree
        .rows(dir, &ids)
        .into_iter()
        .map(|r| r.name)
        .collect()
}

fn child(archive: &Archive, dir: NodeId, name: &str) -> NodeId {
    *archive
        .tree
        .node(dir)
        .children
        .iter()
        .find(|id| &*archive.tree.node(**id).name == name)
        .unwrap()
}

#[tokio::test]
async fn version_matches_lock() {
    let sb = Sandbox::new();
    assert_eq!(
        engine(&sb).version().await.unwrap(),
        common::lock_field("", "version")
    );
}

#[tokio::test]
async fn opens_a_plain_7z() {
    let sb = Sandbox::new();
    source(&sb);
    run(&sb.root, ["a", "-bsp0", "in/x.7z", "src"], Input::Closed).assert_code(0);
    let archive = opened(open(&sb, "x.7z", None).await);
    assert_eq!(archive.format, "7z");
    assert_eq!(archive.access, Access::Direct);
    assert_eq!(archive.encryption, Encryption::None);
    assert!(archive.unsafe_entries.is_empty());
    let src = child(&archive, NodeId::ROOT, "src");
    assert_eq!(names(&archive, src), ["dir", "a.txt"]);
    let dir = child(&archive, src, "dir");
    assert_eq!(names(&archive, dir), ["été.txt", "file2.txt", "file10.txt"]);
    let summary = archive.summary();
    assert_eq!(
        (summary.entries, summary.total_size, summary.root_count),
        (6, 5, 1)
    );
}

#[tokio::test]
async fn hidden_names_lock_then_unlock_with_retry() {
    let sb = Sandbox::new();
    source(&sb);
    run(
        &sb.root,
        ["a", "-bsp0", "-p", "-mhe=on", "in/x.7z", "src"],
        Input::Password(PASSWORD),
    )
    .assert_code(0);
    assert!(matches!(open(&sb, "x.7z", None).await, Ok(Opened::Locked)));
    let wrong = Password::new("wrong".into()).unwrap();
    assert_eq!(
        open(&sb, "x.7z", Some(&wrong)).await.err(),
        Some(AppError::WrongPasswordOrCorrupt)
    );
    let archive = opened(open(&sb, "x.7z", Some(&password())).await);
    assert!(archive.names_hidden && archive.content_encrypted);
    assert_eq!(archive.encryption, Encryption::Aes);
    assert_eq!(names(&archive, NodeId::ROOT), ["src"]);
}

#[tokio::test]
async fn visible_names_with_encrypted_content_open_without_password() {
    let sb = Sandbox::new();
    source(&sb);
    run(
        &sb.root,
        ["a", "-bsp0", "-p", "in/x.zip", "src"],
        Input::Password("ascii only"),
    )
    .assert_code(0);
    run(
        &sb.root,
        ["a", "-bsp0", "-p", "-mem=AES256", "in/aes.zip", "src"],
        Input::Password("ascii only"),
    )
    .assert_code(0);
    let zip = opened(open(&sb, "x.zip", None).await);
    assert!(!zip.names_hidden && zip.content_encrypted);
    assert_eq!(
        zip.encryption,
        Encryption::ZipCrypto,
        "« Chiffrement faible »"
    );
    assert_eq!(
        opened(open(&sb, "aes.zip", None).await).encryption,
        Encryption::Aes
    );
}

/// Visible names, encrypted content: the password given at the first
/// extraction is checked on the smallest encrypted file, for every cipher.
#[tokio::test]
async fn content_passwords_are_checked_before_use() {
    let sb = Sandbox::new();
    source(&sb);
    std::fs::write(sb.root.join("src/big.txt"), "x".repeat(200_000)).unwrap();
    for (name, extra) in [
        ("zipcrypto.zip", None),
        ("aes.zip", Some("-mem=AES256")),
        ("content.7z", None),
    ] {
        let mut args = vec!["a", "-bsp0", "-p"];
        args.extend(extra);
        let target = format!("in/{name}");
        args.extend([target.as_str(), "src"]);
        run(&sb.root, args, Input::Password("ascii only")).assert_code(0);

        let archive = opened(open(&sb, name, None).await);
        assert!(archive.content_encrypted, "{name}");
        let engine = engine(&sb);
        for wrong in ["ascii onlY", "x", "ascii only "] {
            let wrong = Password::new(wrong.into()).unwrap();
            assert_eq!(
                archive.check_password(&engine, &wrong, None).await,
                Err(AppError::WrongPasswordOrCorrupt),
                "{name} accepted {wrong:?}"
            );
        }
        let right = Password::new("ascii only".into()).unwrap();
        assert_eq!(
            archive.check_password(&engine, &right, None).await,
            Ok(()),
            "{name}"
        );
    }
}

/// The inspector: details of one entry, totals of a selection, previews read
/// into memory (encrypted, piped, cut short).
#[tokio::test]
async fn inspector_details_and_previews() {
    use furozip_core::inspect::{self, PreviewKind, TEXT_LIMIT};
    use furozip_core::tree::RowKind;

    let sb = Sandbox::new();
    source(&sb);
    // a tiny valid PNG (1×1)
    let png: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0,
        0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 10, 0x49, 0x44, 0x41,
        0x54, 0x78, 0x9C, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0D, 0x0A, 0x2D, 0xB4, 0, 0, 0, 0, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    std::fs::write(sb.root.join("src/dot.png"), png).unwrap();
    let long = "ligne accentuée\n".repeat(30_000);
    std::fs::write(sb.root.join("src/long.txt"), &long).unwrap();
    run(&sb.root, ["a", "-bsp0", "in/x.zip", "src"], Input::Closed).assert_code(0);
    run(
        &sb.root,
        ["a", "-bsp0", "-ttar", "in/x.tar", "src"],
        Input::Closed,
    )
    .assert_code(0);
    run(
        &sb.root.join("in"),
        ["a", "-bsp0", "-tgzip", "x.tar.gz", "x.tar"],
        Input::Closed,
    )
    .assert_code(0);
    run(
        &sb.root,
        ["a", "-bsp0", "-p", "-mem=AES256", "in/locked.zip", "src"],
        Input::Password("ascii only"),
    )
    .assert_code(0);
    let engine = engine(&sb);

    for name in ["x.zip", "x.tar.gz"] {
        let archive = opened(open(&sb, name, None).await);
        let src = child(&archive, NodeId::ROOT, "src");
        let dot = child(&archive, src, "dot.png");
        let details = inspect::details(&archive, dot, false);
        assert_eq!(
            (details.kind, details.folder.as_str()),
            (RowKind::File, "src")
        );
        assert_eq!(
            details.preview,
            PreviewKind::Image {
                mime: "image/png".into()
            }
        );
        // TAR stores no checksum per file
        assert_eq!(details.crc.is_some(), name == "x.zip", "{name}: CRC");
        let bytes = archive
            .read_preview(&engine, dot, None, None)
            .await
            .unwrap();
        assert_eq!(bytes, png, "{name}");
        let thumbnail = archive
            .read_thumbnail(&engine, dot, None, None)
            .await
            .unwrap();
        assert_eq!(thumbnail, png, "{name}: thumbnail");

        let text = child(&archive, src, "long.txt");
        assert_eq!(
            inspect::preview_kind(&archive, text, false),
            PreviewKind::Text { truncated: true }
        );
        let start = archive
            .read_preview(&engine, text, None, None)
            .await
            .unwrap();
        assert_eq!(start.len() as u64, TEXT_LIMIT, "{name}: cut at the limit");
        assert!(long.as_bytes().starts_with(&start));
        assert!(
            archive
                .read_thumbnail(&engine, text, None, None)
                .await
                .is_err(),
            "{name}: no thumbnail of a text"
        );

        let folder = inspect::details(&archive, src, false);
        assert_eq!(folder.kind, RowKind::Dir);
        let contents = folder.contents.unwrap();
        assert_eq!((contents.files, contents.folders), (6, 1));
        assert_eq!(folder.preview, PreviewKind::None);
    }

    let archive = opened(open(&sb, "x.zip", None).await);
    let src = child(&archive, NodeId::ROOT, "src");
    let dir = child(&archive, src, "dir");
    // a folder and a file inside it, as a search can select them: counted once
    let inside = child(&archive, dir, "file2.txt");
    let summary = inspect::summary(&archive.tree, &[dir, inside]);
    assert_eq!(summary.items, 2);
    assert_eq!((summary.contents.files, summary.contents.folders), (3, 1));
    assert_eq!(summary.size, 4);

    let locked = opened(open(&sb, "locked.zip", None).await);
    let src = child(&locked, NodeId::ROOT, "src");
    let dot = child(&locked, src, "dot.png");
    assert_eq!(
        inspect::preview_kind(&locked, dot, false),
        PreviewKind::Locked
    );
    assert_eq!(
        locked.read_preview(&engine, dot, None, None).await,
        Err(AppError::PasswordRequired)
    );
    assert_eq!(
        locked.read_thumbnail(&engine, dot, None, None).await,
        Err(AppError::PasswordRequired)
    );
    let password = Password::new("ascii only".into()).unwrap();
    assert_eq!(
        locked
            .read_preview(&engine, dot, Some(&password), None)
            .await
            .unwrap(),
        png
    );
    assert!(
        inspect::details(&locked, dot, false)
            .method
            .unwrap()
            .contains("AES")
    );
}

#[tokio::test]
async fn compressed_tarballs_are_traversed() {
    let sb = Sandbox::new();
    source(&sb);
    run(&sb.root, ["a", "-bsp0", "in/x.tar", "src"], Input::Closed).assert_code(0);
    for (codec, ext) in [("gzip", "gz"), ("bzip2", "bz2"), ("xz", "xz")] {
        let name = format!("x.tar.{ext}");
        run(
            &sb.root,
            [
                "a",
                "-bsp0",
                &format!("-t{codec}"),
                &format!("in/{name}"),
                "in/x.tar",
            ],
            Input::Closed,
        )
        .assert_code(0);
        let archive = opened(open(&sb, &name, None).await);
        assert_eq!(archive.access, Access::Piped, "{name}");
        assert_eq!(archive.format, format!("tar.{ext}"));
        assert_eq!(names(&archive, NodeId::ROOT), ["src"], "{name}");
    }
    // a .gz that is not a tarball stays a single compressed file
    std::fs::write(sb.root.join("notes.txt"), "hello").unwrap();
    run(
        &sb.root,
        ["a", "-bsp0", "-tgzip", "in/notes.txt.gz", "notes.txt"],
        Input::Closed,
    )
    .assert_code(0);
    let single = opened(open(&sb, "notes.txt.gz", None).await);
    assert_eq!(
        (single.access, names(&single, NodeId::ROOT)),
        (Access::Direct, vec!["notes.txt".to_owned()])
    );
    // named like a tarball, but the stream inside is not a tar
    std::fs::write(sb.root.join("fake.tar"), "not a tar at all").unwrap();
    run(
        &sb.root,
        ["a", "-bsp0", "-tgzip", "in/fake.tar.gz", "fake.tar"],
        Input::Closed,
    )
    .assert_code(0);
    let fake = opened(open(&sb, "fake.tar.gz", None).await);
    assert_eq!(
        (fake.access, names(&fake, NodeId::ROOT)),
        (Access::Direct, vec!["fake.tar".to_owned()])
    );
}

#[tokio::test]
async fn damaged_or_foreign_files_are_unreadable() {
    let sb = Sandbox::new();
    std::fs::write(sb.input().join("noise.bin"), common::noise(4096, 3)).unwrap();
    assert!(matches!(
        open(&sb, "noise.bin", None).await,
        Err(AppError::Unreadable { .. })
    ));
    // a truncated .tar.gz: only the decompressing side of the pipeline notices
    source(&sb);
    run(&sb.root, ["a", "-bsp0", "in/x.tar", "src"], Input::Closed).assert_code(0);
    std::fs::write(sb.input().join("big.bin"), common::noise(200_000, 9)).unwrap();
    run(
        &sb.root,
        ["a", "-bsp0", "in/x.tar", "in/big.bin"],
        Input::Closed,
    )
    .assert_code(0);
    run(
        &sb.root,
        ["a", "-bsp0", "-tgzip", "in/x.tar.gz", "in/x.tar"],
        Input::Closed,
    )
    .assert_code(0);
    let bytes = std::fs::read(sb.input().join("x.tar.gz")).unwrap();
    std::fs::write(sb.input().join("cut.tar.gz"), &bytes[..bytes.len() / 2]).unwrap();
    let cut = open(&sb, "cut.tar.gz", None).await;
    assert!(
        matches!(cut, Err(AppError::Unreadable { .. })),
        "{:?}",
        cut.err()
    );
}

#[tokio::test]
async fn file_name_starting_with_a_dash() {
    // the path is made absolute, so an archive called "-y.7z" is a name, not -y
    let sb = Sandbox::new();
    source(&sb);
    run(&sb.root, ["a", "-bsp0", "in/x.7z", "src"], Input::Closed).assert_code(0);
    std::fs::rename(sb.input().join("x.7z"), sb.input().join("-y.7z")).unwrap();
    assert_eq!(
        names(&opened(open(&sb, "-y.7z", None).await), NodeId::ROOT),
        ["src"]
    );
}

#[tokio::test]
async fn missing_file_or_folder_is_reported_plainly() {
    let sb = Sandbox::new();
    let missing = open(&sb, "nope.zip", None).await;
    assert!(
        matches!(&missing, Err(AppError::Io { op, detail }) if op == "open archive" && detail.contains("No such file")),
        "{:?}",
        missing.err()
    );
    std::fs::create_dir(sb.input().join("folder.zip")).unwrap();
    assert!(matches!(
        open(&sb, "folder.zip", None).await,
        Err(AppError::Io { .. })
    ));
}

#[tokio::test]
async fn legacy_names_are_decoded_but_kept_for_7zz() {
    let sb = Sandbox::new();
    let zip = common::zip::write(&[ZipEntry::file(b"\x82t\x82 caf\x82.txt".to_vec(), "x")]);
    std::fs::write(sb.input().join("old.zip"), zip).unwrap();
    let archive = opened(open(&sb, "old.zip", None).await);
    let id = archive.tree.node(NodeId::ROOT).children[0];
    let node = archive.tree.node(id);
    assert_eq!(&*node.name, "été café.txt");
    assert!(node.legacy);
    let expected: Vec<u8> = if cfg!(target_os = "macos") {
        "\u{ef82}t\u{ef82} caf\u{ef82}.txt".as_bytes().to_vec()
    } else {
        b"\x82t\x82 caf\x82.txt".to_vec()
    };
    assert_eq!(archive.tree.raw_path(id), expected);
}

#[tokio::test]
async fn hostile_tar_is_flagged_before_extraction() {
    let sb = Sandbox::new();
    let tar = common::tar::write(&[
        TarEntry::file("ok.txt", "fine"),
        TarEntry::file("../../escaped.txt", "x"),
        TarEntry::file("/etc/escaped.txt", "x"),
        TarEntry::symlink("up", "../../outside"),
        TarEntry::symlink("inside", "ok.txt"),
        TarEntry::hardlink("hard", "/etc/passwd"),
    ]);
    std::fs::write(sb.input().join("h.tar"), tar).unwrap();
    let archive = opened(open(&sb, "h.tar", None).await);
    let mut reasons: Vec<UnsafeReason> = archive.unsafe_entries.iter().map(|u| u.reason).collect();
    reasons.sort_by_key(|r| format!("{r:?}"));
    assert_eq!(
        reasons,
        [
            UnsafeReason::AbsolutePath,
            UnsafeReason::LinkOutside,
            UnsafeReason::LinkOutside,
            UnsafeReason::ParentTraversal
        ]
    );
}

#[tokio::test]
async fn zip_link_targets_are_read_from_the_data() {
    let sb = Sandbox::new();
    let zip = common::zip::write(&[
        ZipEntry::file("ok.txt", "fine"),
        ZipEntry::symlink("good", "ok.txt"),
        ZipEntry::symlink("bad", "../../outside"),
        ZipEntry::file("bad/child.txt", "x"),
        ZipEntry::symlink("abs", "/etc"),
    ]);
    std::fs::write(sb.input().join("links.zip"), zip).unwrap();
    let archive = opened(open(&sb, "links.zip", None).await);
    let link = |name: &str| {
        archive
            .tree
            .node(child(&archive, NodeId::ROOT, name))
            .link
            .as_deref()
            .map(<[u8]>::to_vec)
    };
    assert_eq!(link("good"), Some(b"ok.txt".to_vec()));
    assert_eq!(link("bad"), Some(b"../../outside".to_vec()));
    assert_eq!(link("abs"), Some(b"/etc".to_vec()));
    let flagged: Vec<(&str, UnsafeReason)> = archive
        .unsafe_entries
        .iter()
        .map(|u| (u.path.as_str(), u.reason))
        .collect();
    assert!(
        flagged.contains(&("bad", UnsafeReason::LinkOutside)),
        "{flagged:?}"
    );
    assert!(
        flagged.contains(&("abs", UnsafeReason::LinkOutside)),
        "{flagged:?}"
    );
    assert!(
        flagged.contains(&("bad", UnsafeReason::WriteThroughLink)),
        "{flagged:?}"
    );
    assert!(!flagged.iter().any(|f| f.0 == "good"));
}

#[tokio::test]
async fn seven_z_link_targets_are_read_from_the_data() {
    let sb = Sandbox::new();
    let src = sb.root.join("links");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("ok.txt"), "fine").unwrap();
    std::os::unix::fs::symlink("ok.txt", src.join("good")).unwrap();
    std::os::unix::fs::symlink("../../outside", src.join("bad")).unwrap();
    run(
        &src,
        ["a", "-bsp0", "-snl", "../in/l.7z", "ok.txt", "good", "bad"],
        Input::Closed,
    )
    .assert_code(0);
    let archive = opened(open(&sb, "l.7z", None).await);
    let node = archive.tree.node(child(&archive, NodeId::ROOT, "bad"));
    assert_eq!(node.kind, EntryKind::Symlink);
    assert_eq!(node.link.as_deref(), Some(&b"../../outside"[..]));
    assert_eq!(archive.unsafe_entries.len(), 1);
}

/// A slow PPMd archive, to watch progress and cancel mid-way.
fn slow_archive(sb: &Sandbox) {
    let big = sb.root.join("big");
    std::fs::create_dir_all(&big).unwrap();
    std::fs::write(big.join("one.bin"), common::noise(1_500_000, 1)).unwrap();
    std::fs::write(big.join("two.bin"), common::noise(1_500_000, 2)).unwrap();
    run(
        &sb.root,
        [
            "a",
            "-bsp0",
            "-m0=PPMd",
            "-mx9",
            "-mmt1",
            "in/slow.7z",
            "big",
        ],
        Input::Closed,
    )
    .assert_code(0);
}

#[tokio::test]
async fn progress_is_reported_while_testing() {
    let sb = Sandbox::new();
    slow_archive(&sb);
    let mut seen: Vec<Progress> = Vec::new();
    let mut on_progress = |p: Progress| seen.push(p);
    let archive = sb.input().join("slow.7z");
    let out = engine(&sb)
        .run(
            [
                std::ffi::OsStr::new("t"),
                "-bso0".as_ref(),
                "-bse2".as_ref(),
                "-bsp1".as_ref(),
                archive.as_os_str(),
            ],
            RunOptions {
                progress: Some(&mut on_progress),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(out.status, Status::Ok);
    assert!(seen.len() >= 2, "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0].percent <= w[1].percent));
    assert!(
        seen.iter()
            .any(|p| p.current.as_deref() == Some("big/one.bin")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn cancellation_kills_7zz_promptly() {
    let sb = Sandbox::new();
    slow_archive(&sb);
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let mut on_progress = move |p: Progress| {
        if p.percent > 0 {
            trigger.cancel();
        }
    };
    let dest = format!("-o{}", sb.dest().display());
    let archive = sb.input().join("slow.7z");
    let started = Instant::now();
    let result = engine(&sb)
        .run(
            [
                std::ffi::OsStr::new("x"),
                "-bso0".as_ref(),
                "-bsp1".as_ref(),
                dest.as_ref(),
                archive.as_os_str(),
            ],
            RunOptions {
                progress: Some(&mut on_progress),
                cancel: Some(&cancel),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(result.err(), Some(AppError::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn cancelling_before_the_end_of_a_listing() {
    let sb = Sandbox::new();
    source(&sb);
    run(&sb.root, ["a", "-bsp0", "in/x.7z", "src"], Input::Closed).assert_code(0);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let result = Archive::open(&engine(&sb), &sb.input().join("x.7z"), None, Some(&cancel)).await;
    assert!(matches!(result, Err(AppError::Cancelled)));
}
