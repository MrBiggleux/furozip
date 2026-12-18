//! The sidecar itself: pinned version and digest, minimum macOS, supported
//! formats, and the shape of the `-slt` listing the parser will rely on.

mod common;

use common::{Input, Sandbox, run};
use sha2::{Digest, Sha256};

#[test]
fn version_matches_lock() {
    let sb = Sandbox::new();
    let banner = run(&sb.root, ["i"], Input::Closed).assert_code(0).out();
    let want = format!("7-Zip (z) {} ", common::lock_field("", "version"));
    assert!(banner.contains(&want), "banner was:\n{banner}");
}

#[test]
fn binary_digest_matches_lock() {
    let bytes = std::fs::read(common::seven_zip()).unwrap();
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        got,
        common::lock_field(common::host_triple(), "binary_sha256")
    );
}

/// Furozip targets macOS 14; the sidecar must not require anything newer.
#[cfg(target_os = "macos")]
#[test]
fn minimum_macos_is_compatible() {
    let bytes = std::fs::read(common::seven_zip()).unwrap();
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!(u32_at(0), 0xfeed_facf, "expected a thin 64-bit Mach-O");
    let mut at = 32;
    let mut minos = None;
    for _ in 0..u32_at(16) {
        if u32_at(at) == 0x32 {
            // LC_BUILD_VERSION: platform, minos (xxxx.yy.zz)
            minos = Some(u32_at(at + 12));
        }
        at += u32_at(at + 4) as usize;
    }
    let minos = minos.expect("LC_BUILD_VERSION");
    let (major, minor) = (minos >> 16, (minos >> 8) & 0xff);
    println!("7zz requires macOS {major}.{minor}");
    assert!((major, minor) <= (14, 0));
}

#[test]
fn reads_every_v1_format() {
    let sb = Sandbox::new();
    let formats = run(&sb.root, ["i"], Input::Closed).assert_code(0).out();
    for name in [
        "7z", "zip", "tar", "gzip", "bzip2", "xz", "zstd", "Rar", "Rar5", "Iso", "Udf", "Dmg",
        "Hfs", "APFS", "Cab", "Arj", "Lzh", "Cpio", "Xar", "Wim",
    ] {
        let found = formats
            .lines()
            .any(|l| l.split_whitespace().any(|w| w.eq_ignore_ascii_case(name)));
        assert!(found, "format {name} missing from `7zz i`");
    }
}

/// Fields of `l -slt` that the step 2 parser depends on, per format.
#[test]
fn slt_listing_shape() {
    let sb = Sandbox::new();
    let src = sb.root.join("src");
    std::fs::create_dir_all(src.join("dir")).unwrap();
    std::fs::write(src.join("dir/file.txt"), b"hello").unwrap();

    // 7z has no `Folder` field: directories are recognised by `Attributes = D...`.
    for (archive, required) in [
        (
            "x.7z",
            &[
                "Path",
                "Size",
                "Packed Size",
                "Modified",
                "Attributes",
                "Encrypted",
                "Method",
            ][..],
        ),
        (
            "x.zip",
            &[
                "Path",
                "Folder",
                "Size",
                "Packed Size",
                "Modified",
                "Attributes",
                "Encrypted",
                "Method",
            ][..],
        ),
        (
            "x.tar",
            &[
                "Path",
                "Folder",
                "Size",
                "Packed Size",
                "Modified",
                "Mode",
                "Symbolic Link",
                "Hard Link",
            ][..],
        ),
    ] {
        run(
            &sb.root,
            ["a", "-bso0", "-bsp0", archive, "src"],
            Input::Closed,
        )
        .assert_code(0);
        let listing = run(&sb.root, ["l", "-slt", archive], Input::Closed).assert_code(0);
        for key in required {
            assert!(
                !listing.slt(key).is_empty(),
                "{archive}: no `{key} =` field\n{}",
                listing.out()
            );
        }
        let paths = listing.slt_paths_raw();
        assert_eq!(paths.len(), 3, "{archive}: src, src/dir, src/dir/file.txt");
        let dirs = if archive == "x.7z" {
            listing
                .slt("Attributes")
                .iter()
                .filter(|a| a.starts_with('D'))
                .count()
        } else {
            listing.slt("Folder").iter().filter(|f| *f == "+").count()
        };
        assert_eq!(dirs, 2, "{archive}: src and src/dir are directories");
        // "----------" separates the archive block from the entries
        assert!(listing.out().contains("\n----------\n"));
    }
}
