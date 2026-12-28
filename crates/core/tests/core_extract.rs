//! Extraction against the real 7zz: where things land, what a selection writes,
//! conflicts, cancellation, hostile archives, legacy names, tarballs.

mod common;

use std::collections::VecDeque;
use std::path::Path;

use common::tar::TarEntry;
use common::zip::ZipEntry;
use common::{Input, Sandbox, run, tree};
use furozip_core::AppError;
use furozip_core::archive::{Archive, Opened};
use furozip_core::engine::{CancellationToken, Engine, Progress};
use furozip_core::extract::{
    Conflict, ConflictChoice, Extracted, Reporter, Request, Resolution, Selection, extract,
    landing, needs_password,
};
use furozip_core::secret::Password;
use furozip_core::staging::Journal;
use furozip_core::tree::{MacFiles, NodeId, RowKind};

fn engine(sb: &Sandbox) -> Engine {
    let scratch = sb.root.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    Engine::new(common::seven_zip(), scratch)
}

/// Files under `<root>/files`, then archived from there.
fn files(sb: &Sandbox, entries: &[(&str, &str)]) {
    for (path, data) in entries {
        let path = sb.root.join("files").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }
}

fn archive_files(sb: &Sandbox, archive: &str, items: &[&str]) {
    let mut args = vec!["a", "-bsp0", archive];
    args.extend_from_slice(items);
    run(&sb.root.join("files"), args, Input::Closed).assert_code(0);
}

async fn open(sb: &Sandbox, name: &str) -> Archive {
    match Archive::open(&engine(sb), &sb.input().join(name), None, None).await {
        Ok(Opened::Open(archive)) => *archive,
        Ok(Opened::Locked) => panic!("locked"),
        Err(e) => panic!("open failed: {e:?}"),
    }
}

/// Node at a display path such as "src/dir/été.txt".
fn node(archive: &Archive, path: &str) -> NodeId {
    let tree = &archive.tree;
    path.split('/').fold(NodeId::ROOT, |dir, name| {
        *tree
            .node(dir)
            .children
            .iter()
            .find(|id| &*tree.node(**id).name == name)
            .unwrap_or_else(|| panic!("{name} not in {path}"))
    })
}

fn entries(archive: &Archive, base: &str, paths: &[&str]) -> Selection {
    let base_id = if base.is_empty() {
        NodeId::ROOT
    } else {
        node(archive, base)
    };
    let prefix = if base.is_empty() {
        String::new()
    } else {
        format!("{base}/")
    };
    Selection::Entries {
        base: base_id,
        nodes: paths
            .iter()
            .map(|p| node(archive, &format!("{prefix}{p}")))
            .collect(),
    }
}

/// A reporter that answers conflicts from a script.
#[derive(Default)]
struct Script {
    answers: VecDeque<Option<Resolution>>,
    asked: Vec<Conflict>,
    progress: Vec<Progress>,
    cancel_on_progress: Option<CancellationToken>,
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
        if let Some(cancel) = &self.cancel_on_progress {
            cancel.cancel();
        }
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

async fn extract_to(
    sb: &Sandbox,
    archive: &Archive,
    selection: Selection,
    reporter: &mut Script,
    cancel: &CancellationToken,
) -> furozip_core::Result<Extracted> {
    extract_with(sb, archive, selection, None, reporter, cancel).await
}

async fn extract_with(
    sb: &Sandbox,
    archive: &Archive,
    selection: Selection,
    password: Option<&Password>,
    reporter: &mut Script,
    cancel: &CancellationToken,
) -> furozip_core::Result<Extracted> {
    extract_request(
        sb,
        archive,
        selection,
        password,
        MacFiles::Hide,
        reporter,
        cancel,
    )
    .await
}

async fn extract_request(
    sb: &Sandbox,
    archive: &Archive,
    selection: Selection,
    password: Option<&Password>,
    mac_files: MacFiles,
    reporter: &mut Script,
    cancel: &CancellationToken,
) -> furozip_core::Result<Extracted> {
    let journal = Journal::new(sb.root.join("state/staging.txt"));
    let result = extract(
        &engine(sb),
        Request {
            archive,
            selection,
            destination: &sb.dest(),
            password,
            mac_files,
        },
        &journal,
        reporter,
        cancel,
    )
    .await;
    assert_no_leftovers(sb);
    result
}

/// No staging folder in the destination, nothing left in the journal.
#[track_caller]
fn assert_no_leftovers(sb: &Sandbox) {
    let staging: Vec<String> = std::fs::read_dir(sb.dest())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".furozip-"))
        .collect();
    assert!(staging.is_empty(), "staging left behind: {staging:?}");
    assert!(
        !sb.root.join("state/staging.txt").exists(),
        "journal not emptied"
    );
}

async fn extract_all(sb: &Sandbox, archive: &Archive) -> Extracted {
    extract_to(
        sb,
        archive,
        Selection::All,
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap()
}

fn read(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[tokio::test]
async fn one_item_at_the_root_goes_straight_into_the_destination() {
    let sb = Sandbox::new();
    files(&sb, &[("src/a.txt", "a"), ("src/dir/été.txt", "b")]);
    archive_files(&sb, "../in/one.7z", &["src"]);
    let archive = open(&sb, "one.7z").await;

    let done = extract_all(&sb, &archive).await;
    assert_eq!(tree(&sb.dest()), ["src/a.txt", "src/dir/été.txt"]);
    assert_eq!((done.written, done.skipped), (2, 0));
    assert_eq!(done.top_level, [sb.dest().join("src")]);
}

#[tokio::test]
async fn an_archive_deleted_since_it_was_opened_is_named() {
    let sb = Sandbox::new();
    files(&sb, &[("a.txt", "a"), ("b.txt", "b")]);
    archive_files(&sb, "../in/gone.zip", &["a.txt", "b.txt"]);
    let archive = open(&sb, "gone.zip").await;
    std::fs::remove_file(sb.input().join("gone.zip")).unwrap();
    let result = extract_to(
        &sb,
        &archive,
        Selection::All,
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await;
    assert_eq!(
        result.err(),
        Some(AppError::ArchiveMissing {
            name: "gone.zip".into()
        })
    );
    // not even the folder named after the archive
    assert!(std::fs::read_dir(sb.dest()).unwrap().next().is_none());
}

#[tokio::test]
async fn several_items_at_the_root_get_a_folder_named_after_the_archive() {
    let sb = Sandbox::new();
    files(&sb, &[("a.txt", "a"), ("dir/b.txt", "b")]);
    archive_files(&sb, "../in/Photos.zip", &["a.txt", "dir"]);
    let archive = open(&sb, "Photos.zip").await;

    let done = extract_all(&sb, &archive).await;
    assert_eq!(tree(&sb.dest()), ["Photos/a.txt", "Photos/dir/b.txt"]);
    assert_eq!(done.top_level, [sb.dest().join("Photos")]);

    // the folder exists now: extracting again merges into it, asking file by file
    let mut script = Script::answering([answer(ConflictChoice::KeepBoth, true)]);
    let again = extract_to(
        &sb,
        &archive,
        Selection::All,
        &mut script,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(script.asked.len(), 1, "asked once, then applied to all");
    assert_eq!(script.asked[0].name, "a.txt");
    assert_eq!(script.asked[0].folder, "Photos");
    assert_eq!(
        tree(&sb.dest()),
        [
            "Photos/a 2.txt",
            "Photos/a.txt",
            "Photos/dir/b 2.txt",
            "Photos/dir/b.txt"
        ]
    );
    assert_eq!((again.written, again.skipped), (2, 0));

    // a file already holds the folder's name: the folder gets the next free name
    sb.reset_dest();
    std::fs::write(sb.dest().join("Photos"), "a file").unwrap();
    let done = extract_all(&sb, &archive).await;
    assert_eq!(done.top_level, [sb.dest().join("Photos 2")]);
    assert_eq!(read(sb.dest().join("Photos")), "a file");
}

#[tokio::test]
async fn macos_files_stay_behind_unless_shown() {
    let sb = Sandbox::new();
    // as the Finder's « Compress » writes it, plus a stray `.DS_Store`
    files(
        &sb,
        &[
            ("Photos/a.jpg", "a"),
            ("Photos/._a.jpg", "attributes"),
            ("Photos/.DS_Store", "view"),
            ("__MACOSX/Photos/._a.jpg", "attributes"),
        ],
    );
    archive_files(&sb, "../in/Finder.zip", &["Photos", "__MACOSX"]);
    let archive = open(&sb, "Finder.zip").await;

    // `__MACOSX` hidden: one item at the root, which goes straight in
    let done = extract_all(&sb, &archive).await;
    assert_eq!(tree(&sb.dest()), ["Photos/a.jpg"]);
    assert_eq!((done.written, done.skipped), (1, 0));
    assert_eq!(done.top_level, [sb.dest().join("Photos")]);

    sb.reset_dest();
    let done = extract_request(
        &sb,
        &archive,
        Selection::All,
        None,
        MacFiles::Show,
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    let mut written = tree(&sb.dest());
    written.sort();
    assert_eq!(
        written,
        [
            "Finder/Photos/.DS_Store",
            "Finder/Photos/._a.jpg",
            "Finder/Photos/a.jpg",
            "Finder/__MACOSX/Photos/._a.jpg",
        ]
    );
    assert_eq!(done.written, 4);
}

/// « Extract Here » with several items: the app makes the folder, then
/// selects what the root shows, which lands as is, `__MACOSX` left out.
#[tokio::test]
async fn the_items_shown_at_the_root_land_without_a_second_folder() {
    let sb = Sandbox::new();
    files(
        &sb,
        &[
            ("a.txt", "a"),
            ("dir/b.txt", "b"),
            ("__MACOSX/._a.txt", "attributes"),
        ],
    );
    archive_files(&sb, "../in/Photos.zip", &["a.txt", "dir", "__MACOSX"]);
    let archive = open(&sb, "Photos.zip").await;
    let shown: Vec<NodeId> = archive
        .tree
        .shown_children(NodeId::ROOT, MacFiles::Hide)
        .collect();
    assert_eq!(shown.len(), 2);

    let done = extract_to(
        &sb,
        &archive,
        Selection::Entries {
            base: NodeId::ROOT,
            nodes: shown,
        },
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(tree(&sb.dest()), ["a.txt", "dir/b.txt"]);
    assert_eq!(done.written, 2);
}

/// The decoys of `engine_extract`: same names at several levels, wildcards.
fn decoys(sb: &Sandbox) -> &'static str {
    files(
        sb,
        &[
            ("src/a.txt", "1"),
            ("src/sub/b.txt", "2"),
            ("src/sub/deep/c.txt", "3"),
            ("src/other/sub/b.txt", "decoy"),
            ("src/other/[x]*?.txt", "wild"),
            ("src/other/été.txt", "accent"),
            ("a.txt", "root decoy"),
            ("sub/b.txt", "root decoy"),
        ],
    );
    archive_files(sb, "../in/s.7z", &["src", "a.txt", "sub"]);
    "s.7z"
}

#[tokio::test]
async fn a_selection_writes_only_the_chosen_entries_relative_to_the_folder_shown() {
    let sb = Sandbox::new();
    let archive = open(&sb, decoys(&sb)).await;
    let cancel = CancellationToken::new();

    // from "src": a folder and a file, written without the "src/" prefix
    let done = extract_to(
        &sb,
        &archive,
        entries(&archive, "src", &["sub", "a.txt"]),
        &mut Script::default(),
        &cancel,
    )
    .await
    .unwrap();
    assert_eq!(tree(&sb.dest()), ["a.txt", "sub/b.txt", "sub/deep/c.txt"]);
    assert_eq!(read(sb.dest().join("a.txt")), "1");
    assert_eq!(
        done.top_level,
        [sb.dest().join("a.txt"), sb.dest().join("sub")]
    );

    // search results from "src": nested entries keep their path below it; a
    // folder and its own content selected together are written once
    sb.reset_dest();
    let selection = entries(
        &archive,
        "src",
        &[
            "other/[x]*?.txt",
            "other/été.txt",
            "sub/deep",
            "sub/deep/c.txt",
        ],
    );
    extract_to(&sb, &archive, selection, &mut Script::default(), &cancel)
        .await
        .unwrap();
    assert_eq!(
        tree(&sb.dest()),
        ["other/[x]*?.txt", "other/été.txt", "sub/deep/c.txt"]
    );

    // at the root
    sb.reset_dest();
    extract_to(
        &sb,
        &archive,
        entries(&archive, "", &["sub"]),
        &mut Script::default(),
        &cancel,
    )
    .await
    .unwrap();
    assert_eq!(tree(&sb.dest()), ["sub/b.txt"]);
    assert_eq!(read(sb.dest().join("sub/b.txt")), "root decoy");
}

#[tokio::test]
async fn what_lands_is_the_first_folder_of_each_path() {
    let sb = Sandbox::new();
    files(
        &sb,
        &[
            ("src/a.txt", "a"),
            ("src/dir/b.txt", "b"),
            ("src/dir/c.txt", "c"),
        ],
    );
    archive_files(&sb, "../in/land.zip", &["src"]);
    let archive = open(&sb, "land.zip").await;
    let tree = &archive.tree;
    let names = |ids: Vec<NodeId>| -> Vec<String> {
        ids.into_iter()
            .map(|id| tree.node(id).name.to_string())
            .collect()
    };

    // a folder's own list: the rows themselves
    let rows = entries(&archive, "src", &["a.txt", "dir"]);
    assert_eq!(names(landing(tree, &rows)), ["a.txt", "dir"]);
    // search results under `src`: `dir` once, for both of its files
    let found = entries(&archive, "src", &["dir/b.txt", "dir/c.txt", "a.txt"]);
    assert_eq!(names(landing(tree, &found)), ["a.txt", "dir"]);
    assert_eq!(names(landing(tree, &Selection::All)), ["src"]);
}

#[tokio::test]
async fn implicit_folders_can_be_selected() {
    let sb = Sandbox::new();
    // no folder entries at all, as many ZIP tools write them
    let zip = common::zip::write(&[
        ZipEntry::file("docs/a.txt", "a"),
        ZipEntry::file("docs/sub/b.txt", "b"),
        ZipEntry::file("docsy.txt", "decoy"),
    ]);
    std::fs::write(sb.input().join("flat.zip"), zip).unwrap();
    let archive = open(&sb, "flat.zip").await;
    assert!(archive.tree.node(node(&archive, "docs")).implicit);

    extract_to(
        &sb,
        &archive,
        entries(&archive, "", &["docs"]),
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(tree(&sb.dest()), ["docs/a.txt", "docs/sub/b.txt"]);
}

#[tokio::test]
async fn conflicts_replace_keep_both_or_skip_file_by_file() {
    let sb = Sandbox::new();
    files(
        &sb,
        &[
            ("src/1.txt", "new 1"),
            ("src/2.txt", "new 2"),
            ("src/3.txt", "new 3"),
            ("src/dir/4.txt", "new 4"),
            ("src/fresh.txt", "new"),
        ],
    );
    archive_files(&sb, "../in/c.7z", &["src"]);
    let archive = open(&sb, "c.7z").await;
    for (path, data) in [
        ("src/1.txt", "old 1"),
        ("src/2.txt", "old 2"),
        ("src/3.txt", "old 3"),
        ("src/dir/4.txt", "old 4"),
        ("src/mine.txt", "untouched"),
    ] {
        let path = sb.dest().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }

    let mut script = Script::answering([
        answer(ConflictChoice::Replace, false),
        answer(ConflictChoice::KeepBoth, false),
        answer(ConflictChoice::Skip, true), // 3.txt, then dir/4.txt without asking
    ]);
    let done = extract_to(
        &sb,
        &archive,
        Selection::All,
        &mut script,
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    let asked: Vec<&str> = script.asked.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        asked,
        ["1.txt", "2.txt", "3.txt"],
        "folders merge without a question"
    );
    assert_eq!(script.asked[0].existing.kind, RowKind::File);
    assert_eq!(script.asked[0].existing.size, Some(5));
    assert!(script.asked[0].incoming.modified.is_some());
    assert_eq!(read(sb.dest().join("src/1.txt")), "new 1");
    assert_eq!(read(sb.dest().join("src/2.txt")), "old 2");
    assert_eq!(read(sb.dest().join("src/2 2.txt")), "new 2");
    assert_eq!(read(sb.dest().join("src/3.txt")), "old 3");
    assert_eq!(read(sb.dest().join("src/dir/4.txt")), "old 4");
    assert_eq!(read(sb.dest().join("src/fresh.txt")), "new");
    assert_eq!(read(sb.dest().join("src/mine.txt")), "untouched");
    assert_eq!((done.written, done.skipped), (3, 2));
}

#[tokio::test]
async fn a_folder_is_never_replaced_by_a_file() {
    let sb = Sandbox::new();
    files(&sb, &[("x/item", "file from the archive")]);
    archive_files(&sb, "../in/f.zip", &["x"]);
    let archive = open(&sb, "f.zip").await;
    std::fs::create_dir_all(sb.dest().join("x/item")).unwrap();
    std::fs::write(sb.dest().join("x/item/keep.txt"), "mine").unwrap();

    let mut script = Script::answering([answer(ConflictChoice::Replace, false)]);
    extract_to(
        &sb,
        &archive,
        Selection::All,
        &mut script,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(script.asked[0].existing.kind, RowKind::Dir);
    assert_eq!(read(sb.dest().join("x/item/keep.txt")), "mine");
    assert_eq!(read(sb.dest().join("x/item 2")), "file from the archive");
}

#[tokio::test]
async fn stopping_at_a_conflict_leaves_no_partial_state() {
    let sb = Sandbox::new();
    files(&sb, &[("src/a.txt", "new a"), ("src/b.txt", "new b")]);
    archive_files(&sb, "../in/s.7z", &["src"]);
    let archive = open(&sb, "s.7z").await;
    std::fs::create_dir_all(sb.dest().join("src")).unwrap();
    std::fs::write(sb.dest().join("src/a.txt"), "old a").unwrap();

    let mut script = Script::answering([None]);
    let result = extract_to(
        &sb,
        &archive,
        Selection::All,
        &mut script,
        &CancellationToken::new(),
    )
    .await;
    assert_eq!(result.unwrap_err(), AppError::Cancelled);
    assert_eq!(tree(&sb.dest()), ["src/a.txt"]);
    assert_eq!(read(sb.dest().join("src/a.txt")), "old a");
}

#[tokio::test]
async fn cancelling_while_7zz_writes_leaves_nothing() {
    let sb = Sandbox::new();
    let big = sb.root.join("files/big");
    std::fs::create_dir_all(&big).unwrap();
    std::fs::write(big.join("one.bin"), common::noise(1_500_000, 1)).unwrap();
    std::fs::write(big.join("two.bin"), common::noise(1_500_000, 2)).unwrap();
    // PPMd at -mx9, single-threaded: slow enough to be caught mid-way
    run(
        &sb.root.join("files"),
        [
            "a",
            "-bsp0",
            "-m0=PPMd",
            "-mx9",
            "-mmt1",
            "../in/slow.7z",
            "big",
        ],
        Input::Closed,
    )
    .assert_code(0);
    let archive = open(&sb, "slow.7z").await;

    let cancel = CancellationToken::new();
    let mut script = Script {
        cancel_on_progress: Some(cancel.clone()),
        ..Default::default()
    };
    let result = extract_to(&sb, &archive, Selection::All, &mut script, &cancel).await;
    assert_eq!(result.unwrap_err(), AppError::Cancelled);
    assert!(!script.progress.is_empty());
    assert_eq!(std::fs::read_dir(sb.dest()).unwrap().count(), 0);
}

#[tokio::test]
async fn hostile_archives_write_nothing_anywhere() {
    let sb = Sandbox::new();
    let tar = common::tar::write(&[
        TarEntry::file("ok.txt", "fine"),
        TarEntry::file("../../escaped.txt", "x"),
        TarEntry::symlink("up", "../../outside"),
    ]);
    std::fs::write(sb.input().join("h.tar"), tar).unwrap();
    let archive = open(&sb, "h.tar").await;
    let before = sb.outside_dest();

    let result = extract_to(
        &sb,
        &archive,
        Selection::All,
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await;
    assert!(matches!(result, Err(AppError::UnsafeEntries { entries }) if entries.len() == 2));
    assert_eq!(std::fs::read_dir(sb.dest()).unwrap().count(), 0);
    sb.assert_nothing_escaped(&before);
}

#[tokio::test]
async fn a_selected_link_may_not_point_above_the_selection() {
    let sb = Sandbox::new();
    // fine for the archive as a whole: the link stays inside it
    let tar = common::tar::write(&[
        TarEntry::file("secret.txt", "s"),
        TarEntry::dir("docs/"),
        TarEntry::dir("docs/sub/"),
        TarEntry::symlink("docs/sub/l", "../../secret.txt"),
        TarEntry::file("docs/sub/ok.txt", "ok"),
    ]);
    std::fs::write(sb.input().join("l.tar"), tar).unwrap();
    let archive = open(&sb, "l.tar").await;
    assert!(archive.unsafe_entries.is_empty());

    // but extracted from "docs", it would point outside the destination
    let result = extract_to(
        &sb,
        &archive,
        entries(&archive, "docs", &["sub"]),
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await;
    assert!(
        matches!(result, Err(AppError::UnsafeEntries { .. })),
        "{result:?}"
    );
    assert_eq!(std::fs::read_dir(sb.dest()).unwrap().count(), 0);

    // extracting everything keeps it valid
    extract_all(&sb, &archive).await;
    sb.assert_links_stay_inside();
}

#[tokio::test]
async fn legacy_names_are_written_decoded() {
    let sb = Sandbox::new();
    // CP437 "été.txt" with no UTF-8 flag, as old Windows tools wrote it
    let zip = common::zip::write(&[
        ZipEntry::file(&b"r\x82sum\x82/\x82t\x82.txt"[..], "legacy"),
        ZipEntry::file("plain.txt", "p"),
    ]);
    std::fs::write(sb.input().join("old.zip"), zip).unwrap();
    let archive = open(&sb, "old.zip").await;

    extract_all(&sb, &archive).await;
    assert_eq!(tree(&sb.dest()), ["old/plain.txt", "old/résumé/été.txt"]);

    // A selection inside a legacy folder finds it after renaming. Selections go
    // through a UTF-8 list file: on macOS 7zz lists legacy bytes as valid UTF-8
    // (U+EF80…, docs/engine.md row 21), on Linux as raw bytes it then refuses.
    if cfg!(not(target_os = "macos")) {
        return;
    }
    sb.reset_dest();
    extract_to(
        &sb,
        &archive,
        entries(&archive, "résumé", &["été.txt"]),
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(tree(&sb.dest()), ["été.txt"]);
}

#[tokio::test]
async fn compressed_tarballs_extract_through_the_pipeline() {
    let sb = Sandbox::new();
    files(
        &sb,
        &[("site/index.html", "<h1>"), ("site/css/a.css", "a{}")],
    );
    run(
        &sb.root.join("files"),
        ["a", "-bsp0", "-ttar", "../in/site.tar", "site"],
        Input::Closed,
    )
    .assert_code(0);
    run(
        &sb.root,
        ["a", "-bsp0", "-tgzip", "in/site.tar.gz", "in/site.tar"],
        Input::Closed,
    )
    .assert_code(0);
    let archive = open(&sb, "site.tar.gz").await;
    assert_eq!(archive.format, "tar.gz");

    extract_all(&sb, &archive).await;
    assert_eq!(tree(&sb.dest()), ["site/css/a.css", "site/index.html"]);

    sb.reset_dest();
    extract_to(
        &sb,
        &archive,
        entries(&archive, "site", &["css"]),
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(tree(&sb.dest()), ["css/a.css"]);
}

#[tokio::test]
async fn encrypted_content_asks_for_the_password_before_writing() {
    let sb = Sandbox::new();
    files(&sb, &[("secret/a.txt", "a"), ("secret/b.txt", "bb")]);
    run(
        &sb.root.join("files"),
        ["a", "-bsp0", "-p", "../in/e.7z", "secret"],
        Input::Password("pw"),
    )
    .assert_code(0);
    let archive = open(&sb, "e.7z").await;
    assert!(archive.content_encrypted);
    assert!(needs_password(&archive, &Selection::All));

    let without = extract_to(
        &sb,
        &archive,
        Selection::All,
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await;
    assert_eq!(without.unwrap_err(), AppError::PasswordRequired);
    assert_eq!(std::fs::read_dir(sb.dest()).unwrap().count(), 0);

    let wrong = Password::new("nope".into()).unwrap();
    let result = extract_with(
        &sb,
        &archive,
        Selection::All,
        Some(&wrong),
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await;
    assert_eq!(result.unwrap_err(), AppError::WrongPasswordOrCorrupt);
    assert_eq!(
        std::fs::read_dir(sb.dest()).unwrap().count(),
        0,
        "nothing written with a wrong password"
    );

    let right = Password::new("pw".into()).unwrap();
    let done = extract_with(
        &sb,
        &archive,
        Selection::All,
        Some(&right),
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(done.written, 2);
    assert_eq!(read(sb.dest().join("secret/b.txt")), "bb");
}

#[tokio::test]
async fn plain_entries_of_a_partly_encrypted_archive_need_no_password() {
    let sb = Sandbox::new();
    files(&sb, &[("plain.txt", "p"), ("locked.txt", "l")]);
    archive_files(&sb, "../in/mixed.zip", &["plain.txt"]);
    run(
        &sb.root.join("files"),
        ["a", "-bsp0", "-p", "../in/mixed.zip", "locked.txt"],
        Input::Password("pw"),
    )
    .assert_code(0);
    let archive = open(&sb, "mixed.zip").await;
    let plain = entries(&archive, "", &["plain.txt"]);
    assert!(!needs_password(&archive, &plain));
    assert!(needs_password(
        &archive,
        &entries(&archive, "", &["locked.txt"])
    ));
    assert!(needs_password(&archive, &Selection::All));

    let done = extract_to(
        &sb,
        &archive,
        plain,
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(done.written, 1);
    assert_eq!(read(sb.dest().join("plain.txt")), "p");
}

#[tokio::test]
async fn hidden_names_always_need_the_password() {
    let sb = Sandbox::new();
    files(&sb, &[("a.txt", "a")]);
    run(
        &sb.root.join("files"),
        ["a", "-bsp0", "-p", "-mhe=on", "../in/h.7z", "a.txt"],
        Input::Password("pw"),
    )
    .assert_code(0);
    let password = Password::new("pw".into()).unwrap();
    let Ok(Opened::Open(archive)) = Archive::open(
        &engine(&sb),
        &sb.input().join("h.7z"),
        Some(&password),
        None,
    )
    .await
    else {
        panic!("not opened");
    };
    assert!(needs_password(&archive, &entries(&archive, "", &["a.txt"])));
    let done = extract_with(
        &sb,
        &archive,
        Selection::All,
        Some(&password),
        &mut Script::default(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(done.written, 1);
}

/// Archive Utility does the same: Gatekeeper must still check what came out
/// of a downloaded archive.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn the_quarantine_attribute_is_carried_over() {
    let sb = Sandbox::new();
    files(
        &sb,
        &[("app/run.sh", "#!/bin/sh"), ("app/lib/x.dylib", "x")],
    );
    archive_files(&sb, "../in/q.zip", &["app"]);
    let value = b"0083;67600000;Safari;";
    mark_quarantined(&sb.input().join("q.zip"), value);
    let archive = open(&sb, "q.zip").await;

    extract_all(&sb, &archive).await;
    for path in ["app", "app/run.sh", "app/lib", "app/lib/x.dylib"] {
        let got = std::process::Command::new("xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(sb.dest().join(path))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&got.stdout).trim(),
            "0083;67600000;Safari;",
            "{path}"
        );
    }
}

#[cfg(target_os = "macos")]
fn mark_quarantined(path: &Path, value: &[u8]) {
    let status = std::process::Command::new("xattr")
        .args(["-w", "com.apple.quarantine"])
        .arg(String::from_utf8_lossy(value).as_ref())
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}
