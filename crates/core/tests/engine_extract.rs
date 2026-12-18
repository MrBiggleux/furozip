//! Extraction of a selection, `-bsp1` progress, cancellation and the
//! overwrite prompt that a closed stdin turns into an abort.

mod common;

use std::process::Command;
use std::time::{Duration, Instant};

use common::{Input, Sandbox, run, tree};

/// An archive full of decoys: same names at several levels, wildcard characters.
fn decoys(sb: &Sandbox) {
    for (path, data) in [
        ("src/a.txt", "1"),
        ("src/sub/b.txt", "2"),
        ("src/sub/deep/c.txt", "3"),
        ("src/other/sub/b.txt", "decoy"),
        ("src/other/[x]*?.txt", "wild"),
        ("src/other/été.txt", "accent"),
        ("a.txt", "root decoy"),
        ("sub/b.txt", "root decoy"),
    ] {
        let path = sb.root.join("files").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }
    let files = sb.root.join("files");
    run(
        &files,
        ["a", "-bsp0", "../in/s.7z", "src", "a.txt", "sub"],
        Input::Closed,
    )
    .assert_code(0);
}

fn extract_selection(sb: &Sandbox, selection: &[&str]) -> Vec<String> {
    sb.reset_dest();
    let mut args = vec![
        "x".to_owned(),
        "-bsp0".to_owned(),
        "-spd".to_owned(),
        format!("-o{}", sb.dest().display()),
        "in/s.7z".to_owned(),
    ];
    args.extend(selection.iter().map(|s| (*s).to_owned()));
    run(&sb.root, args, Input::Closed).assert_code(0);
    tree(&sb.dest())
}

#[test]
fn selection_writes_only_the_chosen_entries() {
    let sb = Sandbox::new();
    decoys(&sb);
    // A directory brings its whole subtree; nothing else at any level.
    assert_eq!(
        extract_selection(&sb, &["src/sub"]),
        ["src/sub/b.txt", "src/sub/deep/c.txt"]
    );
    // A root-level name must not match the same name deeper in the tree.
    assert_eq!(extract_selection(&sb, &["a.txt"]), ["a.txt"]);
    assert_eq!(extract_selection(&sb, &["sub/b.txt"]), ["sub/b.txt"]);
    // -spd: wildcard characters are literal.
    assert_eq!(
        extract_selection(&sb, &["src/other/[x]*?.txt"]),
        ["src/other/[x]*?.txt"]
    );
    assert_eq!(
        extract_selection(&sb, &["src/other/été.txt"]),
        ["src/other/été.txt"]
    );
}

#[test]
fn selection_from_a_utf8_list_file() {
    let sb = Sandbox::new();
    decoys(&sb);
    // Large selections go through a list file rather than argv.
    let list = sb.root.join("list.txt");
    std::fs::write(&list, "src/sub\nsrc/other/[x]*?.txt\nsrc/other/été.txt\n").unwrap();
    let got = extract_selection(&sb, &["-scsUTF-8", "@list.txt"]);
    assert_eq!(
        got,
        [
            "src/other/[x]*?.txt",
            "src/other/été.txt",
            "src/sub/b.txt",
            "src/sub/deep/c.txt"
        ]
    );
}

/// A PPMd archive of incompressible data: slow enough to observe progress (a few seconds).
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

#[test]
fn progress_is_reported_on_stdout_with_bsp1() {
    let sb = Sandbox::new();
    slow_archive(&sb);
    let dest = format!("-o{}", sb.dest().display());
    let done = run(
        &sb.root,
        ["x", "-bso0", "-bse2", "-bsp1", &dest, "in/slow.7z"],
        Input::Closed,
    )
    .assert_code(0);
    let lines = common::progress_lines(&done.stdout);
    let percents: Vec<u32> = lines.iter().filter_map(|l| common::percent(l)).collect();
    println!("progress lines: {lines:?}");
    assert!(percents.len() >= 3, "{lines:?}");
    assert!(
        percents.windows(2).all(|w| w[0] <= w[1]),
        "not monotonic: {percents:?}"
    );
    // "NN% <files done> - <current entry>"
    assert!(
        lines
            .iter()
            .any(|l| l.contains("% ") && l.ends_with("big/one.bin")),
        "{lines:?}"
    );
}

/// Starts the slow extraction and waits until it is past 0%.
fn start_and_wait(sb: &Sandbox) -> std::process::Child {
    slow_archive(sb);
    let dest = format!("-o{}", sb.dest().display());
    let mut child = common::spawn(
        &sb.root,
        common::Env::Furozip,
        ["x", "-bso0", "-bse2", "-bsp1", &dest, "in/slow.7z"],
        Input::Closed,
    );
    common::read_until(&mut child, |seen| {
        common::progress_lines(seen)
            .iter()
            .filter_map(|l| common::percent(l))
            .any(|p| p > 0)
    });
    child
}

#[test]
fn cancel_with_sigterm_stops_and_leaves_partial_files() {
    let sb = Sandbox::new();
    let child = start_and_wait(&sb);
    let started = Instant::now();
    let status = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let out = child.wait_with_output().unwrap();
    println!(
        "SIGTERM: exit {:?} after {:?}, stderr: {}, left: {:?}",
        out.status.code(),
        started.elapsed(),
        String::from_utf8_lossy(&out.stderr),
        tree(&sb.dest())
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "7zz must stop promptly"
    );
    assert_eq!(
        out.status.code(),
        Some(255),
        "7zz traps SIGTERM: 'Break signaled', exit 255"
    );
    // 7zz does not clean up after itself: Furozip deletes its staging directory.
    assert!(
        !tree(&sb.dest()).is_empty(),
        "expected a partial file to document"
    );
}

#[test]
fn cancel_with_sigkill_leaves_partial_files() {
    let sb = Sandbox::new();
    let mut child = start_and_wait(&sb);
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), None, "killed by signal");
    assert!(!tree(&sb.dest()).is_empty());
}

#[test]
fn duplicate_entry_prompts_and_closed_stdin_aborts() {
    // Even an empty destination can trigger the overwrite question when the
    // archive holds the same path twice (legal in tar).
    let sb = Sandbox::new();
    let tar = common::tar::write(&[
        common::tar::TarEntry::file("same.txt", "first"),
        common::tar::TarEntry::file("same.txt", "second"),
        common::tar::TarEntry::file("after.txt", "after"),
    ]);
    std::fs::write(sb.input().join("dup.tar"), tar).unwrap();
    let dest = format!("-o{}", sb.dest().display());

    let asked = run(&sb.root, ["x", "-bsp0", &dest, "in/dup.tar"], Input::Closed).assert_code(255);
    assert!(asked.all().contains("Break signaled"), "{}", asked.all());

    // -aou: keep both, the later copy is renamed. Furozip extracts with it.
    sb.reset_dest();
    run(
        &sb.root,
        ["x", "-bsp0", "-aou", &dest, "in/dup.tar"],
        Input::Closed,
    )
    .assert_code(0);
    assert_eq!(tree(&sb.dest()), ["after.txt", "same.txt", "same_1.txt"]);
}
