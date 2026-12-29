//! Changing an archive against the real 7zz: delete, rename, move and new
//! folder, in every format that can be rewritten, encrypted or not, with the
//! unusual paths and names real archives have. The archive is left as it was
//! whenever the change is refused, cancelled or cannot be checked.

mod common;

use std::collections::VecDeque;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use common::tar::{self, TarEntry};
use common::{Input, Sandbox, run};
use furozip_core::archive::{Archive, Opened};
use furozip_core::edit::{Change, Request, check, edit};
use furozip_core::engine::{CancellationToken, Engine, Progress};
use furozip_core::extract::{Conflict, ConflictChoice, Reporter, Resolution};
use furozip_core::secret::Password;
use furozip_core::staging::Journal;
use furozip_core::tar_headers::Headers;
use furozip_core::tree::{NodeId, Tree};
use furozip_core::update::{self, Updated, updatable};
use furozip_core::{AppError, Result};

const FORMATS: [&str; 3] = ["zip", "7z", "tar"];

fn engine(sb: &Sandbox) -> Engine {
    let scratch = sb.root.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    Engine::new(common::seven_zip(), scratch)
}

/// Answers conflicts from a script.
#[derive(Default)]
struct Script {
    answers: VecDeque<ConflictChoice>,
    asked: Vec<String>,
}

impl Script {
    fn answering(answers: impl IntoIterator<Item = ConflictChoice>) -> Self {
        Script {
            answers: answers.into_iter().collect(),
            asked: Vec::new(),
        }
    }
}

impl Reporter for Script {
    fn progress(&mut self, progress: Progress) {
        assert_eq!(progress.current, None);
    }

    async fn conflict(&mut self, conflict: Conflict) -> Option<Resolution> {
        self.asked.push(conflict.name);
        self.answers.pop_front().map(|choice| Resolution {
            choice,
            apply_to_all: false,
        })
    }
}

/// `<in>/<name>`, holding `files` (a trailing `/` for a listed folder).
/// Only what is named has an entry: `docs/a.txt` alone leaves `docs` implied.
fn archive_of(sb: &Sandbox, name: &str, files: &[&str], switches: &[&str]) -> PathBuf {
    let src = sb.root.join(format!("src-{name}"));
    for file in files {
        let path = src.join(file);
        if file.ends_with('/') {
            std::fs::create_dir_all(&path).unwrap();
        } else {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, file).unwrap();
        }
    }
    let path = sb.input().join(name);
    let mut args: Vec<String> = ["a", "-spd", "-r-"].map(String::from).to_vec();
    args.extend(switches.iter().map(|s| (*s).to_owned()));
    args.push(path.to_string_lossy().into());
    args.push("--".into());
    args.extend(files.iter().map(|f| f.trim_end_matches('/').to_owned()));
    run(&src, &args, Input::Closed).assert_code(0);
    path
}

const BASE: [&str; 4] = ["docs/a.txt", "docs/sub/x.txt", "notes.txt", "other/a.txt"];

async fn open(sb: &Sandbox, path: &Path, password: Option<&Password>) -> Box<Archive> {
    match Archive::open(&engine(sb), path, password, None)
        .await
        .unwrap()
    {
        Opened::Open(archive) => archive,
        Opened::Locked => panic!("locked"),
    }
}

fn node(tree: &Tree, path: &str) -> NodeId {
    tree.find(path.as_bytes())
        .unwrap_or_else(|| panic!("no {path} in {:?}", paths(tree)))
}

fn nodes(tree: &Tree, paths: &[&str]) -> Vec<NodeId> {
    paths.iter().map(|path| node(tree, path)).collect()
}

/// Every path, folders ending in `/`, sorted.
fn paths(tree: &Tree) -> Vec<String> {
    let mut all: Vec<String> = tree
        .ids()
        .map(|id| {
            let mut path = tree.display_path(NodeId::ROOT, id);
            if tree.node(id).size.is_some() && tree.node(id).crc.is_none() {
                let is_dir = tree.node(id).kind == furozip_core::listing::EntryKind::Dir;
                path.push_str(if is_dir { "/" } else { "" });
            }
            path
        })
        .collect();
    all.sort();
    all
}

async fn change(
    sb: &Sandbox,
    archive: &Archive,
    change: Change,
    password: Option<&Password>,
    script: &mut Script,
) -> Result<Updated> {
    let request = Request {
        archive,
        change: &change,
        password,
    };
    let journal = Journal::new(sb.root.join("journal.txt"));
    let result = edit(
        &engine(sb),
        &request,
        &journal,
        script,
        &CancellationToken::new(),
    )
    .await;
    // no staging folder left, whatever happened
    for entry in std::fs::read_dir(archive.path.parent().unwrap()).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(!name.to_string_lossy().starts_with(".furozip"), "{name:?}");
    }
    if let Ok(updated) = &result
        && let Some(fresh) = &updated.archive
    {
        // what is given back is what the file holds
        assert_eq!(fresh.path, archive.path);
        assert_eq!(fresh.names_hidden, archive.names_hidden);
        fresh.check_unchanged().unwrap();
        let password = password.filter(|_| archive.names_hidden);
        let again = open(sb, &archive.path, password).await;
        assert_eq!(paths(&fresh.tree), paths(&again.tree));
        for item in &updated.items {
            assert!(fresh.tree.find(item).is_some());
        }
    }
    result
}

/// Applies a change expected to work; the archive's paths afterwards.
async fn changed(sb: &Sandbox, archive: &Archive, what: Change) -> Vec<String> {
    let updated = change(sb, archive, what, None, &mut Script::default())
        .await
        .unwrap();
    paths(&updated.archive.expect("something changed").tree)
}

fn content(sb: &Sandbox, path: &Path, entry: &str) -> String {
    let args = ["x", "-so", "-spd", path.to_str().unwrap(), entry];
    let out = run(&sb.root, args, Input::Closed).assert_code(0);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[tokio::test]
async fn deletes_files_and_folders() {
    let sb = Sandbox::new();
    for format in FORMATS {
        let path = archive_of(&sb, &format!("del.{format}"), &BASE, &[]);
        let archive = open(&sb, &path, None).await;
        let targets = nodes(&archive.tree, &["docs/sub", "docs/sub/x.txt", "notes.txt"]);
        let updated = change(
            &sb,
            &archive,
            Change::Delete { nodes: targets },
            None,
            &mut Script::default(),
        )
        .await
        .unwrap();
        // the file inside the deleted folder is not counted twice
        assert_eq!(updated.count, 2, "{format}");
        let archive = updated.archive.unwrap();
        assert_eq!(
            paths(&archive.tree),
            ["docs/", "docs/a.txt", "other/", "other/a.txt"],
            "{format}"
        );
        assert_eq!(content(&sb, &path, "docs/a.txt"), "docs/a.txt");

        // the last file of a folder: the folder stays, though it had no entry
        let what = Change::Delete {
            nodes: nodes(&archive.tree, &["docs/a.txt"]),
        };
        let after = changed(&sb, &archive, what).await;
        assert_eq!(after, ["docs/", "other/", "other/a.txt"], "{format}");

        // everything: an empty archive remains, that can be filled again
        let archive = open(&sb, &path, None).await;
        let what = Change::Delete {
            nodes: nodes(&archive.tree, &["docs", "other"]),
        };
        assert!(changed(&sb, &archive, what).await.is_empty(), "{format}");
        assert!(update::updatable(&*open(&sb, &path, None).await));
    }
}

#[tokio::test]
async fn renames_files_and_folders() {
    let sb = Sandbox::new();
    for format in FORMATS {
        let path = archive_of(&sb, &format!("ren.{format}"), &BASE, &[]);
        let archive = open(&sb, &path, None).await;
        let what = Change::Rename {
            node: node(&archive.tree, "docs"),
            name: " Été 2026 ".into(),
        };
        let updated = change(&sb, &archive, what, None, &mut Script::default())
            .await
            .unwrap();
        assert_eq!(updated.follow(b"docs/sub"), "Été 2026/sub".as_bytes());
        let archive = updated.archive.unwrap();
        assert_eq!(
            paths(&archive.tree),
            [
                "notes.txt",
                "other/",
                "other/a.txt",
                "Été 2026/",
                "Été 2026/a.txt",
                "Été 2026/sub/",
                "Été 2026/sub/x.txt",
            ],
            "{format}"
        );
        // names 7zz could take for something else
        let mut archive = archive;
        let mut current = "notes.txt".to_owned();
        for name in ["-y", "@list", "*.txt", "\"quoted\"", "a\\b", "Notes.txt"] {
            let what = Change::Rename {
                node: node(&archive.tree, &current),
                name: name.into(),
            };
            let updated = change(&sb, &archive, what, None, &mut Script::default())
                .await
                .unwrap();
            archive = updated.archive.unwrap();
            current = name.to_owned();
        }
        assert_eq!(content(&sb, &path, "Notes.txt"), "notes.txt", "{format}");
    }
}

#[tokio::test]
async fn refuses_names_that_cannot_be() {
    let sb = Sandbox::new();
    let path = archive_of(&sb, "names.zip", &BASE, &[]);
    let archive = open(&sb, &path, None).await;
    let before = std::fs::read(&path).unwrap();
    let rename = |name: &str| Change::Rename {
        node: node(&archive.tree, "docs/a.txt"),
        name: name.into(),
    };
    for name in ["", "  ", ".", "..", "a/b", "a\nb"] {
        let result = change(&sb, &archive, rename(name), None, &mut Script::default()).await;
        assert_eq!(result.err(), Some(AppError::InvalidName), "{name:?}");
    }
    let taken = change(&sb, &archive, rename("sub"), None, &mut Script::default()).await;
    assert_eq!(
        taken.err(),
        Some(AppError::NameTaken { name: "sub".into() })
    );
    let folder = Change::NewFolder {
        into: NodeId::ROOT,
        name: "docs".into(),
    };
    let taken = change(&sb, &archive, folder, None, &mut Script::default()).await;
    assert_eq!(
        taken.err(),
        Some(AppError::NameTaken {
            name: "docs".into()
        })
    );
    // its own name: nothing to do, the file is not even rewritten
    let same = change(&sb, &archive, rename("a.txt"), None, &mut Script::default())
        .await
        .unwrap();
    assert!(same.archive.is_none());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[tokio::test]
async fn makes_folders() {
    let sb = Sandbox::new();
    for format in FORMATS {
        let path = archive_of(&sb, &format!("new.{format}"), &BASE, &[]);
        let archive = open(&sb, &path, None).await;
        let what = Change::NewFolder {
            into: node(&archive.tree, "docs/sub"),
            name: "Nouveau dossier".into(),
        };
        let after = changed(&sb, &archive, what).await;
        assert!(
            after.contains(&"docs/sub/Nouveau dossier/".to_owned()),
            "{after:?}"
        );
        assert_eq!(after.len(), 8, "{format}: {after:?}");
    }
}

#[tokio::test]
async fn moves_with_conflicts_settled() {
    let sb = Sandbox::new();
    for format in FORMATS {
        let path = archive_of(&sb, &format!("mv.{format}"), &BASE, &[]);
        let archive = open(&sb, &path, None).await;
        // `other/a.txt` meets `docs/a.txt`: both kept; `docs/sub` is new there
        let what = Change::Move {
            nodes: nodes(&archive.tree, &["other/a.txt", "notes.txt", "docs/a.txt"]),
            into: node(&archive.tree, "docs"),
        };
        let mut script = Script::answering([ConflictChoice::KeepBoth]);
        let updated = change(&sb, &archive, what, None, &mut script)
            .await
            .unwrap();
        assert_eq!(script.asked, ["a.txt"]);
        // docs/a.txt was there already
        assert_eq!(updated.count, 2, "{format}");
        let archive = updated.archive.unwrap();
        assert_eq!(
            paths(&archive.tree),
            [
                "docs/",
                "docs/a 2.txt",
                "docs/a.txt",
                "docs/notes.txt",
                "docs/sub/",
                "docs/sub/x.txt",
                "other/",
            ],
            "{format}"
        );
        assert_eq!(content(&sb, &path, "docs/a 2.txt"), "other/a.txt");

        // replaced: the one that moves wins
        let what = Change::Move {
            nodes: nodes(&archive.tree, &["docs/a.txt"]),
            into: node(&archive.tree, "docs/sub"),
        };
        let archive = change(&sb, &archive, what, None, &mut Script::default())
            .await
            .unwrap()
            .archive
            .unwrap();
        let what = Change::Rename {
            node: node(&archive.tree, "docs/a 2.txt"),
            name: "a.txt".into(),
        };
        let archive = change(&sb, &archive, what, None, &mut Script::default())
            .await
            .unwrap()
            .archive
            .unwrap();
        let what = Change::Move {
            nodes: nodes(&archive.tree, &["docs/a.txt"]),
            into: node(&archive.tree, "docs/sub"),
        };
        let mut script = Script::answering([ConflictChoice::Replace]);
        change(&sb, &archive, what, None, &mut script)
            .await
            .unwrap();
        assert_eq!(content(&sb, &path, "docs/sub/a.txt"), "other/a.txt");
    }
}

#[tokio::test]
async fn what_moves_may_lie_in_what_it_replaces() {
    let sb = Sandbox::new();
    for format in FORMATS {
        let files = ["a/a/deep.txt", "a/beside.txt"];
        let path = archive_of(&sb, &format!("nest.{format}"), &files, &[]);
        let archive = open(&sb, &path, None).await;
        let what = Change::Move {
            nodes: nodes(&archive.tree, &["a/a"]),
            into: NodeId::ROOT,
        };
        let mut script = Script::answering([ConflictChoice::Replace]);
        let updated = change(&sb, &archive, what, None, &mut script)
            .await
            .unwrap();
        let after = paths(&updated.archive.unwrap().tree);
        assert_eq!(after, ["a/", "a/deep.txt"], "{format}");

        let archive = open(&sb, &path, None).await;
        let into_itself = Change::Move {
            nodes: nodes(&archive.tree, &["a"]),
            into: node(&archive.tree, "a"),
        };
        let result = change(&sb, &archive, into_itself, None, &mut Script::default()).await;
        assert_eq!(
            result.err(),
            Some(AppError::IntoItself { name: "a".into() })
        );
    }
}

#[tokio::test]
async fn encrypted_archives_stay_encrypted() {
    let sb = Sandbox::new();
    let secret = format!("p-{}", std::process::id());
    let password = Password::new(secret.clone()).unwrap();
    let given = format!("-p{secret}");
    let cases: [(&str, &[&str], bool); 3] = [
        ("enc.zip", &["-mem=AES256"], false),
        ("enc.7z", &[], true),
        ("hidden.7z", &["-mhe=on"], true),
    ];
    for (name, switches, asks) in cases {
        let mut all = vec![given.as_str()];
        all.extend(switches);
        let path = archive_of(&sb, name, &BASE, &all);
        let hidden = name.starts_with("hidden");
        let archive = open(&sb, &path, hidden.then_some(&password)).await;
        let what = Change::Delete {
            nodes: nodes(&archive.tree, &["notes.txt"]),
        };
        let without = check(&Request {
            archive: &archive,
            change: &what,
            password: None,
        });
        assert_eq!(without.is_err(), asks, "{name}");
        let with = Some(&password);
        let archive = change(&sb, &archive, what, with, &mut Script::default())
            .await
            .unwrap()
            .archive
            .unwrap();
        for what in [
            Change::Rename {
                node: node(&archive.tree, "docs"),
                name: "papers".into(),
            },
            Change::NewFolder {
                into: node(&archive.tree, "other"),
                name: "empty".into(),
            },
        ] {
            let archive = open(&sb, &path, hidden.then_some(&password)).await;
            change(&sb, &archive, what, with, &mut Script::default())
                .await
                .unwrap();
        }
        let archive = open(&sb, &path, hidden.then_some(&password)).await;
        assert_eq!(
            paths(&archive.tree),
            [
                "other/",
                "other/a.txt",
                "other/empty/",
                "papers/",
                "papers/a.txt",
                "papers/sub/",
                "papers/sub/x.txt",
            ],
            "{name}"
        );
        assert!(archive.content_encrypted, "{name}");
        // names hidden before, hidden still; visible before, visible still
        let opened = Archive::open(&engine(&sb), &path, None, None)
            .await
            .unwrap();
        assert_eq!(matches!(opened, Opened::Locked), hidden, "{name}");
        let right = archive.check_password(&engine(&sb), &password, None).await;
        assert_eq!(right, Ok(()), "{name}");
    }
}

/// `tar -cf x.tar .` lists `./docs/a.txt`: 7zz says « OK » to a deletion of
/// that path, and deletes nothing.
#[tokio::test]
async fn paths_that_start_with_a_dot_or_a_slash() {
    let sb = Sandbox::new();
    let src = sb.root.join("dots");
    std::fs::create_dir_all(src.join("docs/sub")).unwrap();
    std::fs::write(src.join("docs/a.txt"), "a").unwrap();
    std::fs::write(src.join("docs/sub/x.txt"), "x").unwrap();
    std::fs::write(src.join("notes.txt"), "n").unwrap();
    let path = sb.input().join("dots.tar");
    let tar = |args: &[&str]| {
        let done = std::process::Command::new("tar")
            .args(args)
            .current_dir(&src)
            .status()
            .unwrap();
        assert!(done.success());
    };
    tar(&["-cf", path.to_str().unwrap(), "."]);
    let archive = open(&sb, &path, None).await;
    let what = Change::Delete {
        nodes: nodes(&archive.tree, &["docs/a.txt", "notes.txt"]),
    };
    assert_eq!(
        changed(&sb, &archive, what).await,
        ["docs/", "docs/sub/", "docs/sub/x.txt"]
    );
    tar(&["-cf", path.to_str().unwrap(), "."]);
    let archive = open(&sb, &path, None).await;
    let what = Change::Move {
        nodes: nodes(&archive.tree, &["docs/sub"]),
        into: NodeId::ROOT,
    };
    assert_eq!(
        changed(&sb, &archive, what).await,
        ["docs/", "docs/a.txt", "notes.txt", "sub/", "sub/x.txt"]
    );
}

/// The `tar` of macOS stores the attributes of nearly every file twice, once
/// as raw bytes: 7zz reads such an archive with a warning (and exit 0), then
/// answers `E_NOTIMPL` to any change.
#[tokio::test]
async fn tars_made_on_a_mac() {
    const RAW: &[u8] = &[1, 2, 0, 0x9a, 0x10, 0xff, 0, 0, 7];
    let encoded: (&str, &[u8]) = ("LIBARCHIVE.xattr.com.apple.provenance", b"AQIAmhD/AAAH");
    let raw: (&str, &[u8]) = ("SCHILY.xattr.com.apple.provenance", RAW);
    let time: (&str, &[u8]) = ("mtime", b"1700000000.25");
    let entries = [
        TarEntry::dir("./"),
        TarEntry::dir("./docs/"),
        TarEntry::file("./docs/été.txt", "accent"),
        TarEntry::file("./notes.txt", vec![b'n'; 1500]),
    ];
    let sb = Sandbox::new();
    let path = sb.input().join("mac.tar");
    let restore = |records: &[(&str, &[u8])]| {
        std::fs::write(&path, tar::write_with(&entries, records)).unwrap();
    };
    type Case = (fn(&Tree) -> Change, &'static [&'static str]);
    let changes: [Case; 4] = [
        (
            |t| Change::Delete {
                nodes: nodes(t, &["docs/été.txt"]),
            },
            &["docs/", "notes.txt"],
        ),
        (
            |t| Change::Rename {
                node: node(t, "docs"),
                name: "Été".into(),
            },
            &["notes.txt", "Été/", "Été/été.txt"],
        ),
        (
            |t| Change::Move {
                nodes: nodes(t, &["notes.txt"]),
                into: node(t, "docs"),
            },
            &["docs/", "docs/notes.txt", "docs/été.txt"],
        ),
        (
            |_| Change::NewFolder {
                into: NodeId::ROOT,
                name: "neuf".into(),
            },
            &["docs/", "docs/été.txt", "neuf/", "notes.txt"],
        ),
    ];
    for (what, after) in changes {
        restore(&[time, encoded, raw]);
        let archive = open(&sb, &path, None).await;
        assert!(updatable(&archive));
        assert_eq!(changed(&sb, &archive, what(&archive.tree)).await, after);
        // read again: nothing left for 7zz to complain about
        let archive = open(&sb, &path, None).await;
        assert_eq!(archive.headers, Headers::Sound);
    }
    assert_eq!(content(&sb, &path, "notes.txt"), "n".repeat(1500));
    assert_eq!(content(&sb, &path, "docs/été.txt"), "accent");

    // stored as raw bytes only: they would be lost, so the archive is not touched
    restore(&[raw]);
    assert!(!updatable(&*open(&sb, &path, None).await));
    // listed by 7zz under another name than its own
    restore(&[("path", b"a much longer name.txt"), encoded, raw]);
    assert!(!updatable(&*open(&sb, &path, None).await));
}

#[tokio::test]
async fn legacy_names() {
    let sb = Sandbox::new();
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/files/ancien-windows.zip");
    let path = sb.input().join("legacy.zip");
    let restore = || {
        std::fs::copy(&sample, &path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    };
    restore();
    let archive = open(&sb, &path, None).await;
    let root = archive.tree.node(NodeId::ROOT).children[0];
    let files = archive.tree.node(root).children.clone();
    assert!(files.len() >= 2 && archive.tree.node(files[0]).legacy);
    let before = paths(&archive.tree);

    let what = Change::Delete {
        nodes: vec![files[0]],
    };
    assert_eq!(changed(&sb, &archive, what).await.len(), before.len() - 1);

    restore();
    let archive = open(&sb, &path, None).await;
    let what = Change::Rename {
        node: root,
        name: "À la mer".into(),
    };
    let after = changed(&sb, &archive, what).await;
    let old = archive.tree.node(root).name.to_string();
    let expected: Vec<String> = before
        .iter()
        .map(|p| p.replacen(&old, "À la mer", 1))
        .collect();
    assert_eq!(after, expected);
}

/// The Finder's own ZIPs keep a file's attributes in a second, hidden entry.
#[tokio::test]
async fn hidden_attributes_follow_their_file() {
    let sb = Sandbox::new();
    let files = [
        "docs/photo.jpg",
        "docs/._other.txt",
        "docs/other.txt",
        "docs/last.txt",
        "__MACOSX/docs/._photo.jpg",
        "__MACOSX/docs/._last.txt",
    ];
    let path = archive_of(&sb, "finder.zip", &files, &[]);
    let archive = open(&sb, &path, None).await;
    let what = Change::Delete {
        nodes: nodes(&archive.tree, &["docs/photo.jpg", "docs/other.txt"]),
    };
    let after = changed(&sb, &archive, what).await;
    assert_eq!(
        after,
        [
            "__MACOSX/",
            "__MACOSX/docs/",
            "__MACOSX/docs/._last.txt",
            "docs/",
            "docs/last.txt",
        ]
    );
    let archive = open(&sb, &path, None).await;
    let what = Change::Rename {
        node: node(&archive.tree, "docs"),
        name: "papers".into(),
    };
    let after = changed(&sb, &archive, what).await;
    assert_eq!(
        after,
        [
            "__MACOSX/",
            "__MACOSX/papers/",
            "__MACOSX/papers/._last.txt",
            "papers/",
            "papers/last.txt",
        ]
    );
}

#[tokio::test]
async fn an_archive_replaced_since_it_was_opened_is_not_touched() {
    let sb = Sandbox::new();
    let path = archive_of(&sb, "same.zip", &BASE, &[]);
    let archive = open(&sb, &path, None).await;
    let other = archive_of(&sb, "other.zip", &["docs/a.txt", "readme.txt"], &[]);
    std::fs::rename(&other, &path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let changed = AppError::ArchiveChanged {
        name: "same.zip".into(),
    };
    let what = Change::Delete {
        nodes: nodes(&archive.tree, &["docs/a.txt"]),
    };
    let result = change(&sb, &archive, what, None, &mut Script::default()).await;
    assert_eq!(result.err(), Some(changed.clone()));
    // adding would have replaced readme.txt without asking
    let source = sb.root.join("readme.txt");
    std::fs::write(&source, "mine").unwrap();
    let request = update::Request {
        archive: &archive,
        sources: &[source],
        into: NodeId::ROOT,
        password: None,
        exclude_mac: true,
        on_conflict: None,
    };
    assert_eq!(update::check(&request), Err(changed));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[tokio::test]
async fn permissions_are_kept_and_a_cancelled_change_leaves_no_trace() {
    let sb = Sandbox::new();
    let path = archive_of(&sb, "mode.zip", &BASE, &[]);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let archive = open(&sb, &path, None).await;
    let what = Change::Delete {
        nodes: nodes(&archive.tree, &["notes.txt"]),
    };
    changed(&sb, &archive, what).await;
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    let archive = open(&sb, &path, None).await;
    let before = std::fs::read(&path).unwrap();
    // the conflict dialog closed: everything stops
    let what = Change::Move {
        nodes: nodes(&archive.tree, &["other/a.txt"]),
        into: node(&archive.tree, "docs"),
    };
    let result = change(&sb, &archive, what, None, &mut Script::default()).await;
    assert_eq!(result.err(), Some(AppError::Cancelled));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
