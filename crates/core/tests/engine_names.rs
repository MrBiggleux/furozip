//! Accented names: round trips through 7z / ZIP / TAR, NFC vs NFD, legacy ZIP
//! code pages, and the effect of a missing locale (GUI app launched from the Finder).

mod common;

use common::zip::ZipEntry;
use common::{Env, Input, Sandbox, run, run_env, tree};

/// The same visible name in both Unicode normal forms.
const NFC: &str = "\u{e9}t\u{e9} caf\u{e9}"; // été café, precomposed
const NFD: &str = "e\u{301}te\u{301} cafe\u{301}"; // été café, decomposed (what macOS often produces)
const OTHERS: [&str; 3] = ["naïve – ñandú", "Ελληνικά", "日本語 😀"];

fn names() -> Vec<String> {
    let mut v = vec![format!("{NFC}.txt"), format!("dir {NFD}/{NFD}.txt")];
    v.extend(OTHERS.iter().map(|n| format!("{n}.txt")));
    v.sort();
    v
}

#[test]
fn accented_names_round_trip_byte_for_byte() {
    for format in ["x.7z", "x.zip", "x.tar"] {
        let sb = Sandbox::new();
        let src = sb.root.join("src");
        for name in names() {
            let path = src.join(&name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, name.as_bytes()).unwrap();
        }
        // On APFS the names keep the form they were created with; read them back as stored.
        let on_disk = tree(&src);

        run(
            &src,
            ["a", "-bsp0", &format!("../in/{format}"), "."],
            Input::Closed,
        )
        .assert_code(0);
        let listing = run(
            &sb.root,
            ["l", "-slt", &format!("in/{format}")],
            Input::Closed,
        )
        .assert_code(0);
        for name in &on_disk {
            assert!(
                listing.slt_paths_raw().contains(&name.as_bytes().to_vec()),
                "{format}: {name:?} not listed byte for byte"
            );
        }
        let dest = format!("-o{}", sb.dest().display());
        run(
            &sb.root,
            ["x", "-bsp0", &dest, &format!("in/{format}")],
            Input::Closed,
        )
        .assert_code(0);
        assert_eq!(
            tree(&sb.dest()),
            on_disk,
            "{format}: names changed after extraction"
        );
    }
}

/// Raw `Path` bytes of the single entry of a hand-made ZIP, and the extracted file name.
fn legacy(entry: ZipEntry, env: Env) -> (Vec<u8>, i32, Vec<Vec<u8>>) {
    let sb = Sandbox::new();
    std::fs::write(sb.input().join("x.zip"), common::zip::write(&[entry])).unwrap();
    let listing = run_env(&sb.root, env, ["l", "-slt", "in/x.zip"], Input::Closed).assert_code(0);
    let dest = format!("-o{}", sb.dest().display());
    let extracted = run_env(
        &sb.root,
        env,
        ["x", "-bsp0", &dest, "in/x.zip"],
        Input::Closed,
    );
    if extracted.code != 0 {
        println!("extraction failed: {}", extracted.all());
    }
    (
        listing.slt_paths_raw().remove(0),
        extracted.code,
        common::tree_raw(&sb.dest()),
    )
}

#[test]
fn zip_with_utf8_flag_is_exact() {
    let name = format!("{NFC}.txt");
    for env in [Env::Furozip, Env::Empty] {
        let (raw, code, files) = legacy(ZipEntry::file(name.clone(), "x").utf8(), env);
        assert_eq!(raw, name.as_bytes());
        assert_eq!(code, 0);
        assert_eq!(files, [name.as_bytes().to_vec()]);
    }
}

#[test]
fn zip_with_utf8_bytes_but_no_flag_is_exact() {
    // What macOS Archive Utility and many Unix tools write.
    let name = format!("{NFD}.txt");
    let (raw, code, files) = legacy(ZipEntry::file(name.clone(), "x"), Env::Furozip);
    assert_eq!(raw, name.as_bytes());
    assert_eq!(code, 0);
    assert_eq!(files, [name.into_bytes()]);
}

/// CP437 / CP850 (MS-DOS, old Windows ZIP tools). "été café" is the same in both.
fn cp850_name() -> Vec<u8> {
    b"\x82t\x82 caf\x82.txt".to_vec()
}

/// What 7zz lists for a name that is not valid UTF-8:
/// - Linux: the raw bytes;
/// - macOS: valid UTF-8 where each invalid byte `b` becomes U+EF00 + `b` (private use area).
fn expected_listing(raw: &[u8]) -> Vec<u8> {
    if cfg!(target_os = "macos") {
        raw.iter()
            .map(|&b| {
                if b < 0x80 {
                    char::from(b)
                } else {
                    char::from_u32(0xEF00 + u32::from(b)).unwrap()
                }
            })
            .collect::<String>()
            .into_bytes()
    } else {
        raw.to_vec()
    }
}

/// Inverse of the macOS escape, as Furozip's parser will apply it: gives back the
/// original bytes, ready to be decoded with a legacy code page for display.
fn original_bytes(listed: &[u8]) -> Vec<u8> {
    match std::str::from_utf8(listed) {
        Ok(text) => text
            .chars()
            .flat_map(|c| match u32::from(c) {
                cp @ 0xEF80..=0xEFFF => vec![(cp - 0xEF00) as u8],
                _ => c.to_string().into_bytes(),
            })
            .collect(),
        Err(_) => listed.to_vec(),
    }
}

#[test]
fn zip_with_legacy_code_page_names() {
    let (raw, code, files) = legacy(ZipEntry::file(cp850_name(), "x"), Env::Furozip);
    println!(
        "legacy CP850 name: listed as {:?} (lossy {:?}), extraction exit {code}, files {files:?}",
        raw,
        String::from_utf8_lossy(&raw)
    );
    // No code-page conversion anywhere, but no loss either: the original bytes are recoverable.
    assert_eq!(raw, expected_listing(&cp850_name()));
    assert_eq!(original_bytes(&raw), cp850_name());
    // Extraction succeeds silently under the listed (unreadable) name:
    // Furozip renames such entries in its staging directory.
    assert_eq!(code, 0);
    assert_eq!(files, [raw]);
}

#[test]
fn zip_legacy_entry_can_be_selected_by_its_listed_name() {
    use std::os::unix::ffi::OsStringExt;
    let sb = Sandbox::new();
    let zip = common::zip::write(&[
        ZipEntry::file(b"dir\x82/\x9cfile.txt".to_vec(), "x"),
        ZipEntry::file(cp850_name(), "decoy"),
        ZipEntry::file("plain.txt", "decoy"),
    ]);
    std::fs::write(sb.input().join("x.zip"), zip).unwrap();
    let listing = run(&sb.root, ["l", "-slt", "in/x.zip"], Input::Closed).assert_code(0);
    // The archive has no entry for the directory itself: take it from the file's path.
    let file = listing
        .slt_paths_raw()
        .into_iter()
        .find(|p| p.ends_with(b"file.txt"))
        .expect("file entry");
    let dir = file.split(|b| *b == b'/').next().unwrap().to_vec();
    let dest = format!("-o{}", sb.dest().display());
    let selected = std::ffi::OsString::from_vec(dir.clone());
    let args: Vec<std::ffi::OsString> = vec![
        "x".into(),
        "-bsp0".into(),
        "-spd".into(),
        dest.into(),
        "in/x.zip".into(),
        selected,
    ];
    run(&sb.root, args, Input::Closed).assert_code(0);
    assert_eq!(common::tree_raw(&sb.dest()), [file]);
}

#[test]
fn zip_code_page_switch_changes_nothing() {
    let sb = Sandbox::new();
    std::fs::write(
        sb.input().join("x.zip"),
        common::zip::write(&[ZipEntry::file(cp850_name(), "x")]),
    )
    .unwrap();
    for switch in ["-mcp=850", "-mcp=437"] {
        let listing =
            run(&sb.root, ["l", "-slt", switch, "in/x.zip"], Input::Closed).assert_code(0);
        let raw = listing.slt_paths_raw().remove(0);
        println!("{switch}: {:?}", String::from_utf8_lossy(&raw));
        assert_eq!(raw, expected_listing(&cp850_name()), "{switch}");
    }
}

#[test]
fn missing_locale_does_not_change_utf8_names() {
    let sb = Sandbox::new();
    let src = sb.root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join(format!("{NFC}.txt")), "x").unwrap();
    run(&sb.root, ["a", "-bsp0", "in/x.7z", "src"], Input::Closed).assert_code(0);
    let with = run_env(
        &sb.root,
        Env::Furozip,
        ["l", "-slt", "in/x.7z"],
        Input::Closed,
    )
    .assert_code(0);
    let without = run_env(
        &sb.root,
        Env::Empty,
        ["l", "-slt", "in/x.7z"],
        Input::Closed,
    )
    .assert_code(0);
    println!(
        "banner without locale: {:?}",
        without.out().lines().find(|l| l.contains("locale="))
    );
    assert_eq!(with.slt_paths_raw(), without.slt_paths_raw());
}
