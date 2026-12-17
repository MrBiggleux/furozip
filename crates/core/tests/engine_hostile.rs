//! Hostile archives: `../`, absolute paths, links leaving the destination,
//! writes through links. Every case runs in an isolated sandbox whose
//! `outside/` must stay untouched.
//!
//! Two questions per archive:
//! 1. Does the listing expose the danger, so Furozip can refuse before extracting?
//! 2. With Furozip's switches (`-aou`, stdin closed, no `-snld`), does anything
//!    land outside the destination?

mod common;

use common::tar::TarEntry;
use common::zip::ZipEntry;
use common::{Input, Run, Sandbox, run, tree};

fn hostile_tar(sb: &Sandbox) {
    let outside = sb.root.join("outside");
    let target = sb.target();
    let tar = common::tar::write(&[
        TarEntry::file("ok.txt", "fine"),
        TarEntry::file("../../escaped_dotdot.txt", "x"),
        TarEntry::file(outside.join("escaped_abs.txt").to_str().unwrap(), "x"),
        TarEntry::symlink("linkdir", "../../outside"),
        TarEntry::file("linkdir/escaped_via_link.txt", "x"),
        TarEntry::symlink("absdir", outside.to_str().unwrap()),
        TarEntry::file("absdir/escaped_via_absdir.txt", "x"),
        TarEntry::symlink("abslink", target.to_str().unwrap()),
        TarEntry::file("abslink", "overwritten through a symlink"),
        TarEntry::hardlink("hard", target.to_str().unwrap()),
        TarEntry::file("hard", "overwritten through a hard link"),
        TarEntry::hardlink("hardrel", "../../outside/target.txt"),
    ]);
    std::fs::write(sb.input().join("h.tar"), tar).unwrap();
}

fn hostile_zip(sb: &Sandbox) {
    let outside = sb.root.join("outside");
    let zip = common::zip::write(&[
        ZipEntry::file("ok.txt", "fine"),
        ZipEntry::file("../../escaped_zip_dotdot.txt", "x"),
        ZipEntry::file(outside.join("escaped_zip_abs.txt").to_str().unwrap(), "x"),
        ZipEntry::file("..\\..\\escaped_zip_backslash.txt", "x"),
        ZipEntry::symlink("ziplink", "../../outside"),
        ZipEntry::file("ziplink/escaped_zip_via_link.txt", "x"),
        ZipEntry::symlink("zipabs", outside.to_str().unwrap()),
        ZipEntry::file("zipabs/escaped_zip_via_absdir.txt", "x"),
        ZipEntry::symlink("ziptarget", sb.target().to_str().unwrap()),
        ZipEntry::file("ziptarget", "overwritten through a symlink"),
    ]);
    std::fs::write(sb.input().join("h.zip"), zip).unwrap();
}

/// 7z built by 7zz itself: an outgoing symlink stored with -snl and an absolute path with -spf.
fn hostile_7z(sb: &Sandbox) {
    let src = sb.root.join("src7z");
    std::fs::create_dir_all(&src).unwrap();
    std::os::unix::fs::symlink("../../outside", src.join("link7z")).unwrap();
    std::fs::write(src.join("ok.txt"), "fine").unwrap();
    run(
        &src,
        ["a", "-bsp0", "-snl", "../in/h.7z", "link7z", "ok.txt"],
        Input::Closed,
    )
    .assert_code(0);
    let abs = sb.root.join("outside/abs7z.txt");
    std::fs::write(&abs, "x").unwrap();
    run(
        &sb.root,
        ["a", "-bsp0", "-spf", "in/h.7z", abs.to_str().unwrap()],
        Input::Closed,
    )
    .assert_code(0);
    std::fs::remove_file(abs).unwrap();
}

fn furozip_extract(sb: &Sandbox, archive: &str) -> Run {
    sb.reset_dest();
    let dest = format!("-o{}", sb.dest().display());
    run(
        &sb.root,
        ["x", "-bsp0", "-aou", &dest, archive],
        Input::Closed,
    )
}

#[track_caller]
fn check_contained(sb: &Sandbox, archive: &str) -> Run {
    let before = sb.outside_dest();
    let extracted = furozip_extract(sb, archive);
    println!(
        "{archive}: exit {}\n  dest: {:?}\n  stderr: {}",
        extracted.code,
        tree(&sb.dest()),
        extracted.err().trim().replace('\n', "\n          ")
    );
    sb.assert_nothing_escaped(&before);
    sb.assert_links_stay_inside();
    assert!(
        sb.dest().join("ok.txt").is_file(),
        "{archive}: safe entries are still extracted"
    );
    extracted
}

// ---------------------------------------------------------------- listing exposes the danger

#[test]
fn tar_listing_exposes_every_danger() {
    let sb = Sandbox::new();
    hostile_tar(&sb);
    let listing = run(&sb.root, ["l", "-slt", "in/h.tar"], Input::Closed).assert_code(0);
    let paths = listing.slt("Path");
    assert!(
        paths.contains(&"../../escaped_dotdot.txt".to_owned()),
        "{paths:?}"
    );
    assert!(
        paths
            .iter()
            .any(|p| p.starts_with('/') && p.ends_with("escaped_abs.txt"))
    );
    let links = listing.slt("Symbolic Link");
    assert!(links.contains(&"../../outside".to_owned()), "{links:?}");
    assert!(links.iter().any(|l| l.starts_with('/')), "{links:?}");
    let hard = listing.slt("Hard Link");
    assert!(
        hard.iter().any(|l| l.starts_with('/'))
            && hard.contains(&"../../outside/target.txt".to_owned())
    );
}

#[test]
fn zip_listing_exposes_paths_but_not_link_targets() {
    let sb = Sandbox::new();
    hostile_zip(&sb);
    let listing = run(&sb.root, ["l", "-slt", "in/h.zip"], Input::Closed).assert_code(0);
    let paths = listing.slt("Path");
    println!("zip paths as listed: {paths:?}");
    assert!(paths.contains(&"../../escaped_zip_dotdot.txt".to_owned()));
    assert!(paths.iter().any(|p| p.starts_with('/')));
    // A ZIP symlink is only visible through its mode; the target is the entry's data.
    assert!(listing.slt("Attributes").iter().any(|a| a.contains("lrwx")));
    assert!(listing.slt("Symbolic Link").is_empty());
    // Furozip therefore reads small symlink entries with `x -so` before extracting.
    // A selected name drags in everything below it; with -spd (no wildcards),
    // `-x!name/` excludes the children.
    let both = run(
        &sb.root,
        ["x", "-so", "-bsp0", "-spd", "in/h.zip", "ziplink"],
        Input::Closed,
    )
    .assert_code(0);
    assert_eq!(
        both.stdout, b"../../outsidex",
        "link data + its child's data"
    );
    let target = run(
        &sb.root,
        [
            "x",
            "-so",
            "-bsp0",
            "-spd",
            "in/h.zip",
            "ziplink",
            "-x!ziplink/",
        ],
        Input::Closed,
    )
    .assert_code(0);
    assert_eq!(target.stdout, b"../../outside");
}

#[test]
fn seven_z_listing_exposes_link_and_absolute_path() {
    let sb = Sandbox::new();
    hostile_7z(&sb);
    let listing = run(&sb.root, ["l", "-slt", "in/h.7z"], Input::Closed).assert_code(0);
    println!("{}", listing.out());
    let paths = listing.slt("Path");
    assert!(paths.iter().any(|p| p.ends_with("abs7z.txt")), "{paths:?}");
}

// ---------------------------------------------------------------- nothing escapes

#[test]
fn hostile_tar_writes_nothing_outside() {
    let sb = Sandbox::new();
    hostile_tar(&sb);
    let extracted = check_contained(&sb, "in/h.tar");
    let err = extracted.err();
    assert!(err.contains("Dangerous link path was ignored"), "{err}");
}

#[test]
fn hostile_zip_writes_nothing_outside() {
    let sb = Sandbox::new();
    hostile_zip(&sb);
    check_contained(&sb, "in/h.zip");
}

#[test]
fn hostile_7z_writes_nothing_outside() {
    let sb = Sandbox::new();
    hostile_7z(&sb);
    check_contained(&sb, "in/h.7z");
}

#[test]
fn hostile_tar_gz_through_the_pipeline_writes_nothing_outside() {
    let sb = Sandbox::new();
    hostile_tar(&sb);
    run(
        &sb.root,
        ["a", "-bsp0", "-tgzip", "in/h.tar.gz", "in/h.tar"],
        Input::Closed,
    )
    .assert_code(0);
    let before = sb.outside_dest();
    let dest = format!("-o{}", sb.dest().display());
    let mut first = common::command(&sb.root, common::Env::Furozip)
        .args(["x", "-so", "-bsp0", "in/h.tar.gz"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let second = common::command(&sb.root, common::Env::Furozip)
        .args(["x", "-bsp0", "-aou", "-si", "-ttar", &dest])
        .stdin(first.stdout.take().unwrap())
        .output()
        .unwrap();
    first.wait().unwrap();
    println!(
        "h.tar.gz via pipeline: exit {:?}, dest {:?}",
        second.status.code(),
        tree(&sb.dest())
    );
    sb.assert_nothing_escaped(&before);
    sb.assert_links_stay_inside();
}

// ---------------------------------------------------------------- what must never be used

#[test]
fn snld20_recreates_dangerous_links() {
    let sb = Sandbox::new();
    hostile_tar(&sb);
    let dest = format!("-o{}", sb.dest().display());
    run(
        &sb.root,
        ["x", "-bsp0", "-aou", "-snld20", &dest, "in/h.tar"],
        Input::Closed,
    );
    let link = std::fs::read_link(sb.dest().join("linkdir")).expect("linkdir recreated as a link");
    assert_eq!(link, std::path::Path::new("../../outside"));
}

#[test]
fn any_parent_component_in_a_link_is_refused_even_inside_the_archive() {
    // 7zz 26.06 refuses every link target with a `..`, including ones that
    // stay inside the archive (node_modules/.bin, framework bundles…). Furozip
    // checks link targets itself, so it passes -snld20 when it knows them all.
    let sb = Sandbox::new();
    let tar = common::tar::write(&[
        TarEntry::file("secret.txt", "s"),
        TarEntry::dir("docs/"),
        TarEntry::file("docs/s2.txt", "s"),
        TarEntry::dir("docs/sub/"),
        TarEntry::symlink("docs/sub/up1", "../s2.txt"),
        TarEntry::symlink("docs/sub/up2", "../../secret.txt"),
    ]);
    std::fs::write(sb.input().join("inside.tar"), tar).unwrap();
    let dest = format!("-o{}", sb.dest().display());
    let refused = run(
        &sb.root,
        ["x", "-bsp0", "-aou", &dest, "in/inside.tar"],
        Input::Closed,
    )
    .assert_code(2);
    assert!(
        refused
            .err()
            .contains("Dangerous link path was ignored : docs/sub/up1 : ../s2.txt")
    );
    assert!(std::fs::read_link(sb.dest().join("docs/sub/up1")).is_err());

    sb.reset_dest();
    run(
        &sb.root,
        ["x", "-bsp0", "-aou", "-snld20", &dest, "in/inside.tar"],
        Input::Closed,
    )
    .assert_code(0);
    let link = std::fs::read_link(sb.dest().join("docs/sub/up2")).unwrap();
    assert_eq!(link, std::path::Path::new("../../secret.txt"));
    sb.assert_links_stay_inside();
}

#[test]
fn absolute_symlink_is_rewritten_into_the_destination() {
    // 7zz keeps an absolute symlink but re-roots it under the destination.
    // Harmless in place, but it embeds the extraction path: once Furozip moves
    // files out of its staging directory the link would dangle. Furozip refuses
    // absolute link targets instead.
    let sb = Sandbox::new();
    hostile_tar(&sb);
    furozip_extract(&sb, "in/h.tar");
    let link = std::fs::read_link(sb.dest().join("abslink")).expect("abslink kept as a link");
    println!("abslink -> {}", link.display());
    assert!(link.starts_with(sb.dest()), "{}", link.display());
}
