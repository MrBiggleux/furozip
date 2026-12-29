//! Adding to an archive against the real 7zz: into its root or one of its
//! folders, in every format that takes files, with conflicts settled like in
//! the Finder, encrypted archives kept encrypted, and the archive left as it
//! was whenever the addition is refused or cancelled.

mod common;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use common::{Input, Sandbox, run};
use furozip_core::AppError;
use furozip_core::archive::{Archive, Opened};
use furozip_core::engine::{CancellationToken, Engine, Progress};
use furozip_core::extract::{Conflict, ConflictChoice, Reporter, Resolution};
use furozip_core::listing::EntryKind;
use furozip_core::secret::Password;
use furozip_core::staging::Journal;
use furozip_core::tree::{NodeId, Tree};
use furozip_core::update::{Request, add, check, updatable};

const FORMATS: [&str; 3] = ["zip", "7z", "tar"];

fn engine(sb: &Sandbox) -> Engine {
    let scratch = sb.root.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    Engine::new(common::seven_zip(), scratch)
}

fn journal(sb: &Sandbox) -> Journal {
    Journal::new(sb.root.join("journal.txt"))
}

/// Answers conflicts from a script.
#[derive(Default)]
struct Script {
    answers: VecDeque<Option<Resolution>>,
    asked: Vec<Conflict>,
    progress: Vec<Progress>,
}

impl Script {
    fn answering(answers: impl IntoIterator<Item = Option<Resolution>>) -> Self {
        Script {
            answers: answers.into_iter().collect(),
            ..Default::default()
        }
    }
}

impl Reporter for Script {
    fn progress(&mut self, progress: Progress) {
        self.progress.push(progress);
    }

    async fn conflict(&mut self, conflict: Conflict) -> Option<Resolution> {
        self.asked.push(conflict);
        self.answers.pop_front().expect("an unexpected conflict")
    }
}

fn answer(choice: ConflictChoice, apply_to_all: bool) -> Option<Resolution> {
    Some(Resolution {
        choice,
        apply_to_all,
    })
}

/// Writes `files` (path → content, a trailing `/` for an empty folder) under `dir`.
fn lay_out(dir: &Path, files: &[(&str, &str)]) {
    for (path, content) in files {
        let path = dir.join(path);
        if path.to_string_lossy().ends_with('/') {
            std::fs::create_dir_all(&path).unwrap();
        } else {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
    }
}

/// `<in>/base.<format>` holding `docs/readme.txt`, `docs/sub/x.txt` and `notes.txt`.
fn base(sb: &Sandbox, format: &str, password: Option<&str>) -> PathBuf {
    let src = sb.root.join(format!("base-{format}"));
    lay_out(
        &src,
        &[
            ("docs/readme.txt", "readme"),
            ("docs/sub/x.txt", "x"),
            ("notes.txt", "old notes"),
        ],
    );
    let path = sb.input().join(format!("base.{format}"));
    let mut args = vec![
        "a".to_owned(),
        format!("-t{format}"),
        path.to_string_lossy().into(),
    ];
    if let Some(password) = password {
        args.push(format!("-p{password}"));
        if format == "7z" {
            args.push("-mhe=on".into());
        }
    }
    args.extend(["docs".into(), "notes.txt".into()]);
    run(&src, &args, Input::Closed).assert_code(0);
    path
}

/// Files to add, in `<root>/new`.
fn new_files(sb: &Sandbox, files: &[(&str, &str)]) -> PathBuf {
    let dir = sb.root.join("new");
    let _ = std::fs::remove_dir_all(&dir);
    lay_out(&dir, files);
    dir
}

async fn open(sb: &Sandbox, path: &Path, password: Option<&Password>) -> Box<Archive> {
    match Archive::open(&engine(sb), path, password, None)
        .await
        .unwrap()
    {
        Opened::Open(archive) => archive,
        Opened::Locked => panic!("locked"),
    }
}

/// The folder at `path` ("" for the root).
fn folder(tree: &Tree, path: &str) -> NodeId {
    let mut id = NodeId::ROOT;
    for part in path.split('/').filter(|p| !p.is_empty()) {
        id = tree
            .node(id)
            .children
            .iter()
            .copied()
            .find(|&c| &*tree.node(c).name == part)
            .unwrap_or_else(|| panic!("no {path}"));
    }
    id
}

/// Every path of the archive, folders ending in `/`, sorted.
fn paths(tree: &Tree) -> Vec<String> {
    let mut all: Vec<String> = tree
        .ids()
        .map(|id| {
            let mut parts = Vec::new();
            let mut cur = id;
            while cur != NodeId::ROOT {
                parts.push(tree.node(cur).name.to_string());
                cur = tree.node(cur).parent;
            }
            parts.reverse();
            let slash = if tree.node(id).kind == EntryKind::Dir {
                "/"
            } else {
                ""
            };
            parts.join("/") + slash
        })
        .collect();
    all.sort();
    all
}

/// The content of `entry`, as 7zz extracts it.
fn content(sb: &Sandbox, archive: &Path, entry: &str, password: Option<&str>) -> String {
    let mut args = vec![
        "e".to_owned(),
        "-so".into(),
        archive.to_string_lossy().into(),
    ];
    if let Some(password) = password {
        args.push(format!("-p{password}"));
    }
    args.push(entry.into());
    String::from_utf8(run(&sb.root, &args, Input::Closed).assert_code(0).stdout).unwrap()
}

/// Nothing but the archives is left next to them: no staging folder.
fn nothing_left(sb: &Sandbox) {
    for entry in std::fs::read_dir(sb.input()).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(name.to_string_lossy().starts_with("base."), "{name:?} left");
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Added {
    added: u32,
    skipped: u32,
}

async fn add_to(
    sb: &Sandbox,
    archive: &Archive,
    sources: &[PathBuf],
    into: &str,
    password: Option<&Password>,
    reporter: &mut Script,
) -> furozip_core::Result<Added> {
    let request = Request {
        archive,
        sources,
        into: folder(&archive.tree, into),
        password,
        exclude_mac: true,
        on_conflict: None,
    };
    let updated = add(
        &engine(sb),
        &request,
        &journal(sb),
        reporter,
        &CancellationToken::new(),
    )
    .await?;
    assert_eq!(updated.archive.is_some(), updated.count > 0);
    Ok(Added {
        added: updated.count,
        skipped: updated.skipped,
    })
}

#[tokio::test]
async fn an_archive_deleted_since_it_was_opened_is_named() {
    let sb = Sandbox::new();
    let dir = new_files(&sb, &[("added.txt", "new")]);
    let gone = AppError::ArchiveMissing {
        name: "base.zip".into(),
    };
    let path = base(&sb, "zip", None);
    let archive = open(&sb, &path, None).await;
    let readme = folder(&archive.tree, "docs/readme.txt");
    std::fs::remove_file(&path).unwrap();
    let sources = [dir.join("added.txt")];
    let added = add_to(&sb, &archive, &sources, "", None, &mut Script::default()).await;
    assert_eq!(added, Err(gone.clone()));
    let preview = archive.read_preview(&engine(&sb), readme, None, None).await;
    assert_eq!(preview, Err(gone.clone()));
    assert!(std::fs::read_dir(sb.input()).unwrap().next().is_none());

    // encrypted: said before the password is asked for, and when it is given
    let secret = format!("p-{}", std::process::id());
    let password = Password::new(secret.clone()).unwrap();
    let path = base(&sb, "zip", Some(&secret));
    let archive = open(&sb, &path, None).await;
    std::fs::remove_file(&path).unwrap();
    let added = add_to(&sb, &archive, &sources, "", None, &mut Script::default()).await;
    assert_eq!(added, Err(gone.clone()));
    let checked = archive.check_password(&engine(&sb), &password, None).await;
    assert_eq!(checked, Err(gone));
}

#[tokio::test]
async fn adds_into_the_root_and_into_a_folder() {
    let sb = Sandbox::new();
    for format in FORMATS {
        let path = base(&sb, format, None);
        let dir = new_files(
            &sb,
            &[
                ("b.txt", "b"),
                ("pics/p.png", "png"),
                ("pics/empty/", ""),
                (".DS_Store", "finder"),
                ("pics/._p.png", "attributes"),
            ],
        );
        let archive = open(&sb, &path, None).await;
        assert!(updatable(&archive));
        let sources = [dir.join("b.txt"), dir.join("pics"), dir.join(".DS_Store")];
        let mut script = Script::default();
        let added = add_to(&sb, &archive, &sources, "docs/sub", None, &mut script)
            .await
            .unwrap();
        assert_eq!(
            added,
            Added {
                added: 2, // .DS_Store left out
                skipped: 0
            },
            "{format}"
        );
        assert!(
            script
                .progress
                .iter()
                .filter_map(|p| p.current.as_deref())
                .all(|c| !c.contains('/'))
        );

        let c = new_files(&sb, &[("c.txt", "c")]).join("c.txt");
        let archive = open(&sb, &path, None).await;
        add_to(&sb, &archive, &[c], "", None, &mut Script::default())
            .await
            .unwrap();

        let archive = open(&sb, &path, None).await;
        assert_eq!(
            paths(&archive.tree),
            [
                "c.txt",
                "docs/",
                "docs/readme.txt",
                "docs/sub/",
                "docs/sub/b.txt",
                "docs/sub/pics/",
                "docs/sub/pics/empty/",
                "docs/sub/pics/p.png",
                "docs/sub/x.txt",
                "notes.txt",
            ],
            "{format}: the Finder's files stay out"
        );
        assert_eq!(content(&sb, &path, "docs/sub/pics/p.png", None), "png");
        assert_eq!(content(&sb, &path, "c.txt", None), "c");
        nothing_left(&sb);
    }
}

#[tokio::test]
async fn root_items_named_like_an_added_one_stay_where_they_are() {
    let sb = Sandbox::new();
    for format in FORMATS {
        let path = base(&sb, format, None);
        // a file named like a root file, and a folder named like the target itself
        let dir = new_files(
            &sb,
            &[("notes.txt", "new notes"), ("docs/inner.txt", "inner")],
        );
        let archive = open(&sb, &path, None).await;
        let sources = [dir.join("notes.txt"), dir.join("docs")];
        add_to(
            &sb,
            &archive,
            &sources,
            "docs",
            None,
            &mut Script::default(),
        )
        .await
        .unwrap();

        let archive = open(&sb, &path, None).await;
        assert_eq!(
            paths(&archive.tree),
            [
                "docs/",
                "docs/docs/",
                "docs/docs/inner.txt",
                "docs/notes.txt",
                "docs/readme.txt",
                "docs/sub/",
                "docs/sub/x.txt",
                "notes.txt",
            ],
            "{format}"
        );
        assert_eq!(content(&sb, &path, "notes.txt", None), "old notes");
        assert_eq!(content(&sb, &path, "docs/notes.txt", None), "new notes");
        assert_eq!(content(&sb, &path, "docs/readme.txt", None), "readme");
    }
}

#[tokio::test]
async fn conflicts_replace_keep_both_or_skip() {
    let sb = Sandbox::new();
    for format in FORMATS {
        let path = base(&sb, format, None);
        let dir = new_files(
            &sb,
            &[
                ("readme.txt", "new readme"),
                ("sub/y.txt", "y"),
                ("y.txt", "skipped"),
            ],
        );
        // into docs: readme.txt kept both, sub replaced whole
        let archive = open(&sb, &path, None).await;
        let mut script = Script::answering([
            answer(ConflictChoice::KeepBoth, false),
            answer(ConflictChoice::Replace, false),
        ]);
        let sources = [dir.join("readme.txt"), dir.join("sub")];
        let added = add_to(&sb, &archive, &sources, "docs", None, &mut script)
            .await
            .unwrap();
        assert_eq!(
            added,
            Added {
                added: 2,
                skipped: 0
            }
        );
        assert_eq!(script.asked.len(), 2);
        assert_eq!(script.asked[0].folder, "docs");
        assert!(script.asked.iter().all(|c| c.replaces_folders));

        // into docs/sub, now holding only y.txt: the other y.txt skipped
        let archive = open(&sb, &path, None).await;
        let mut script = Script::answering([answer(ConflictChoice::Skip, true)]);
        let added = add_to(
            &sb,
            &archive,
            &[dir.join("y.txt")],
            "docs/sub",
            None,
            &mut script,
        )
        .await
        .unwrap();
        assert_eq!(
            added,
            Added {
                added: 0,
                skipped: 1
            }
        );

        let archive = open(&sb, &path, None).await;
        assert_eq!(
            paths(&archive.tree),
            [
                "docs/",
                "docs/readme 2.txt",
                "docs/readme.txt",
                "docs/sub/",
                "docs/sub/y.txt",
                "notes.txt",
            ],
            "{format}: the old sub/x.txt went with its folder"
        );
        assert_eq!(content(&sb, &path, "docs/readme.txt", None), "readme");
        assert_eq!(content(&sb, &path, "docs/readme 2.txt", None), "new readme");
        assert_eq!(content(&sb, &path, "docs/sub/y.txt", None), "y");
        nothing_left(&sb);
    }
}

#[tokio::test]
async fn a_closed_conflict_dialog_cancels_everything() {
    let sb = Sandbox::new();
    let path = base(&sb, "zip", None);
    let before = std::fs::read(&path).unwrap();
    let dir = new_files(&sb, &[("a.txt", "a"), ("notes.txt", "n")]);
    let archive = open(&sb, &path, None).await;
    let mut script = Script::answering([None]);
    let sources = [dir.join("a.txt"), dir.join("notes.txt")];
    let result = add_to(&sb, &archive, &sources, "", None, &mut script).await;
    assert!(matches!(result, Err(AppError::Cancelled)));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    nothing_left(&sb);
}

#[tokio::test]
async fn a_cancelled_addition_leaves_the_archive_as_it_was() {
    let sb = Sandbox::new();
    let path = base(&sb, "7z", None);
    let before = std::fs::read(&path).unwrap();
    let dir = new_files(&sb, &[("a.txt", "a")]);
    let archive = open(&sb, &path, None).await;
    let sources = [dir.join("a.txt")];
    let request = Request {
        archive: &archive,
        sources: &sources,
        into: NodeId::ROOT,
        password: None,
        exclude_mac: true,
        on_conflict: None,
    };
    let cancel = CancellationToken::new();
    cancel.cancel();
    let result = add(
        &engine(&sb),
        &request,
        &journal(&sb),
        &mut Script::default(),
        &cancel,
    )
    .await;
    assert!(matches!(result, Err(AppError::Cancelled)));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    nothing_left(&sb);
}

#[tokio::test]
async fn encrypted_archives_stay_encrypted() {
    let sb = Sandbox::new();
    // made up for this run: a test fixture, not a secret worth writing down
    let secret = format!("test {}", std::process::id());
    let secret = secret.as_str();
    let password = Password::new(secret.into()).unwrap();
    for format in ["zip", "7z"] {
        let path = base(&sb, format, Some(secret));
        let dir = new_files(&sb, &[("secret.txt", "hidden")]);
        let archive = open(&sb, &path, Some(&password)).await;
        let sources = [dir.join("secret.txt")];
        let refused = add_to(
            &sb,
            &archive,
            &sources,
            "docs",
            None,
            &mut Script::default(),
        )
        .await;
        assert!(
            matches!(refused, Err(AppError::PasswordRequired)),
            "{format}"
        );
        add_to(
            &sb,
            &archive,
            &sources,
            "docs",
            Some(&password),
            &mut Script::default(),
        )
        .await
        .unwrap();

        if format == "7z" {
            // the names stay hidden
            let locked = Archive::open(&engine(&sb), &path, None, None)
                .await
                .unwrap();
            assert!(matches!(locked, Opened::Locked));
        }
        let archive = open(&sb, &path, Some(&password)).await;
        assert!(archive.content_encrypted, "{format}");
        assert!(paths(&archive.tree).contains(&"docs/secret.txt".to_owned()));
        assert_eq!(
            content(&sb, &path, "docs/secret.txt", Some(secret)),
            "hidden"
        );
        // without the password, the new entry does not come out
        let args = [
            "e",
            "-so",
            "-pwrong",
            &path.to_string_lossy(),
            "docs/secret.txt",
        ];
        assert_ne!(run(&sb.root, args, Input::Closed).code, 0, "{format}");
    }
}

#[tokio::test]
async fn what_cannot_be_added_is_refused_before_anything_is_written() {
    let sb = Sandbox::new();
    let dir = new_files(&sb, &[("a.txt", "a"), ("other/a.txt", "a")]);

    // a compressed tarball would be rewritten whole
    let src = sb.root.join("tgz");
    lay_out(&src, &[("x.txt", "x")]);
    let tgz = sb.input().join("base.tar.gz");
    run(
        &src,
        ["a", "-tgzip", &tgz.to_string_lossy(), "x.txt"],
        Input::Closed,
    )
    .assert_code(0);
    let archive = open(&sb, &tgz, None).await;
    assert!(!updatable(&archive));

    let path = base(&sb, "zip", None);
    let archive = open(&sb, &path, None).await;
    let refused = |sources: &[PathBuf], into: NodeId| {
        check(&Request {
            archive: &archive,
            sources,
            into,
            password: None,
            exclude_mac: true,
            on_conflict: None,
        })
        .is_err()
    };
    let root = NodeId::ROOT;
    assert!(refused(&[], root), "nothing to add");
    assert!(refused(&[dir.join("missing")], root), "a missing source");
    assert!(
        refused(&[dir.join("a.txt"), dir.join("other/a.txt")], root),
        "two a.txt"
    );
    assert!(
        refused(&[sb.input()], root),
        "the folder holding the archive"
    );
    assert!(
        refused(std::slice::from_ref(&path), root),
        "the archive itself"
    );
    assert!(
        refused(&[dir.join("a.txt")], folder(&archive.tree, "notes.txt")),
        "into a file"
    );
    assert!(!refused(&[dir.join("a.txt")], root));
}

#[tokio::test]
async fn a_folder_without_its_own_entry_is_replaced_whole() {
    // archives made from file paths list `docs/a.txt` but no `docs` entry
    let sb = Sandbox::new();
    for format in FORMATS {
        let src = sb.root.join(format!("implicit-{format}"));
        lay_out(&src, &[("docs/a.txt", "a"), ("docs/b.txt", "b")]);
        let path = sb.input().join(format!("base.implicit.{format}"));
        let args = [
            "a",
            &format!("-t{format}"),
            &path.to_string_lossy(),
            "docs/a.txt",
            "docs/b.txt",
        ];
        run(&src, args, Input::Closed).assert_code(0);

        let dir = new_files(&sb, &[("docs/c.txt", "c")]);
        let archive = open(&sb, &path, None).await;
        let mut script = Script::answering([answer(ConflictChoice::Replace, false)]);
        add_to(&sb, &archive, &[dir.join("docs")], "", None, &mut script)
            .await
            .unwrap();

        let archive = open(&sb, &path, None).await;
        assert_eq!(paths(&archive.tree), ["docs/", "docs/c.txt"], "{format}");
    }
}
