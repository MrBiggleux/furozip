//! Compressed tarballs: 7zz sees a single inner `.tar`; nested type chains are
//! not implemented for stream codecs; a two-process pipeline does traverse them.

mod common;

use std::process::Stdio;

use common::{Input, Sandbox, run, tree};

const CODECS: [(&str, &str); 3] = [("gzip", "tar.gz"), ("bzip2", "tar.bz2"), ("xz", "tar.xz")];

/// in/x.tar plus in/x.tar.gz, in/x.tar.bz2, in/x.tar.xz, all built by 7zz.
fn tarballs(sb: &Sandbox) {
    let src = sb.root.join("src");
    std::fs::create_dir_all(src.join("dir")).unwrap();
    std::fs::write(src.join("a.txt"), "a").unwrap();
    std::fs::write(src.join("dir/été.txt"), "b").unwrap();
    run(&sb.root, ["a", "-bsp0", "in/x.tar", "src"], Input::Closed).assert_code(0);
    for (codec, ext) in CODECS {
        run(
            &sb.root,
            [
                "a",
                "-bsp0",
                &format!("-t{codec}"),
                &format!("in/x.{ext}"),
                "in/x.tar",
            ],
            Input::Closed,
        )
        .assert_code(0);
    }
}

#[test]
fn direct_listing_shows_only_the_inner_tar() {
    let sb = Sandbox::new();
    tarballs(&sb);
    for (codec, ext) in CODECS {
        let listing = run(
            &sb.root,
            ["l", "-slt", &format!("in/x.{ext}")],
            Input::Closed,
        )
        .assert_code(0);
        let paths = listing.slt_paths_raw();
        if codec == "gzip" {
            // gzip stores the original name (FNAME)
            assert_eq!(paths, [b"x.tar".to_vec()], "{ext}");
        } else {
            // bzip2 and xz store no name: the entry has no `Path` line, the parser
            // derives it from the archive name ("x.tar.xz" -> "x.tar").
            assert!(paths.is_empty(), "{ext}: {paths:?}");
        }
        // bzip2 does not know the unpacked size up front; gzip (ISIZE, mod 4 GiB) and xz (index) do.
        let size = listing.slt("Size").pop().unwrap();
        assert_eq!(size.is_empty(), codec == "bzip2", "{ext}: Size = {size:?}");
    }
}

#[test]
fn nested_type_chain_is_not_implemented() {
    let sb = Sandbox::new();
    tarballs(&sb);
    for (codec, ext) in CODECS {
        let listing = run(
            &sb.root,
            ["l", &format!("-ttar.{codec}"), &format!("in/x.{ext}")],
            Input::Closed,
        )
        .assert_code(2);
        assert!(
            listing.err().contains("E_NOTIMPL"),
            "{ext}: {}",
            listing.err()
        );
    }
}

/// `7zz x -so <tarball> | 7zz <args> -si -ttar`
fn pipeline(sb: &Sandbox, tarball: &str, args: &[&str]) -> (i32, i32, String) {
    let mut first = common::command(&sb.root, common::Env::Furozip)
        .args(["x", "-so", "-bsp0", "-bse2", tarball])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let second = common::command(&sb.root, common::Env::Furozip)
        .args(args)
        .args(["-si", "-ttar"])
        .stdin(first.stdout.take().unwrap())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    let first = first.wait().unwrap();
    (
        first.code().unwrap(),
        second.status.code().unwrap(),
        String::from_utf8_lossy(&second.stdout).into_owned(),
    )
}

#[test]
fn pipeline_lists_the_tarball_contents() {
    let sb = Sandbox::new();
    tarballs(&sb);
    for (_, ext) in CODECS {
        let (a, b, out) = pipeline(&sb, &format!("in/x.{ext}"), &["l", "-slt"]);
        assert_eq!((a, b), (0, 0), "{ext}");
        let paths: Vec<&str> = out
            .lines()
            .filter_map(|l| l.strip_prefix("Path = "))
            .collect();
        for want in ["src/a.txt", "src/dir", "src/dir/été.txt"] {
            assert!(paths.contains(&want), "{ext}: {paths:?}");
        }
    }
}

#[test]
fn pipeline_extracts_all_or_a_selection() {
    let sb = Sandbox::new();
    tarballs(&sb);
    let dest = format!("-o{}", sb.dest().display());
    for (_, ext) in CODECS {
        sb.reset_dest();
        let (a, b, _) = pipeline(&sb, &format!("in/x.{ext}"), &["x", "-bsp0", "-aou", &dest]);
        assert_eq!((a, b), (0, 0), "{ext}");
        assert_eq!(tree(&sb.dest()), ["src/a.txt", "src/dir/été.txt"]);

        sb.reset_dest();
        let (a, b, _) = pipeline(
            &sb,
            &format!("in/x.{ext}"),
            &["x", "-bsp0", "-aou", "-spd", &dest, "src/dir"],
        );
        assert_eq!((a, b), (0, 0), "{ext}");
        assert_eq!(tree(&sb.dest()), ["src/dir/été.txt"]);
    }
}

#[test]
fn pipeline_reports_a_truncated_tarball() {
    let sb = Sandbox::new();
    tarballs(&sb);
    let bytes = std::fs::read(sb.input().join("x.tar.gz")).unwrap();
    std::fs::write(sb.input().join("cut.tar.gz"), &bytes[..bytes.len() / 2]).unwrap();
    let (a, b, _) = pipeline(&sb, "in/cut.tar.gz", &["l"]);
    println!("truncated .tar.gz: decompressor exit {a}, tar reader exit {b}");
    // The tar side happily lists what it got: only the decompressor sees the damage,
    // so Furozip must check both exit codes.
    assert_eq!(a, 2, "the decompressing side must report the damage");
}

#[test]
fn single_stream_gzip_is_just_one_file() {
    // a.txt.gz (not a tarball): opening it shows the one decompressed file.
    let sb = Sandbox::new();
    std::fs::write(sb.root.join("note.txt"), "hello").unwrap();
    run(
        &sb.root,
        ["a", "-bsp0", "-tgzip", "in/note.txt.gz", "note.txt"],
        Input::Closed,
    )
    .assert_code(0);
    let listing = run(&sb.root, ["l", "-slt", "in/note.txt.gz"], Input::Closed).assert_code(0);
    assert_eq!(listing.slt_paths_raw(), [b"note.txt".to_vec()]);
}
