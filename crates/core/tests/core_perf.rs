//! Acceptance budget: 100 000 files shown in under 2 s. The core's share
//! (parse + tree + sort of the displayed folder) must stay under 500 ms.
//! Timings are asserted in release builds only:
//!
//! ```bash
//! cargo test --release -p furozip-core --test core_perf -- --nocapture
//! ```

mod common;

use std::time::{Duration, Instant};

use common::Sandbox;
use common::zip::ZipEntry;
use furozip_core::archive::{Archive, Opened};
use furozip_core::engine::Engine;
use furozip_core::listing;
use furozip_core::tree::{MacFiles, NodeId, Sort, SortKey, Tree};

const FILES: usize = 100_000;

fn budget(label: &str, elapsed: Duration, limit_ms: u64) {
    println!("{label}: {elapsed:?} (budget {limit_ms} ms)");
    if !cfg!(debug_assertions) {
        assert!(
            elapsed < Duration::from_millis(limit_ms),
            "{label} over budget: {elapsed:?}"
        );
    }
}

/// `l -slt` output for FILES entries in one flat folder, as 7zz prints a ZIP.
fn synthetic_listing() -> Vec<u8> {
    let mut out = String::from(
        "\nListing archive: big.zip\n\n--\nPath = big.zip\nType = zip\n\n----------\n",
    );
    out.push_str("Path = flat\nFolder = +\nSize = 0\nPacked Size = 0\nModified = 2024-01-01 00:00:00\nAttributes = D drwxr-xr-x\nEncrypted = -\nMethod = Store\n\n");
    for i in 0..FILES {
        out.push_str(&format!(
            "Path = flat/Fichier n°{i} été.txt\nFolder = -\nSize = {i}\nPacked Size = {i}\nModified = 2024-01-01 00:00:{:02}.1234567\nCreated = \nAccessed = \nAttributes = A -rw-r--r--\nEncrypted = -\nComment = \nCRC = 3610A686\nMethod = Deflate\nCharacteristics = NTFS\nHost OS = Unix\nVersion = 20\nVolume Index = 0\nOffset = 0\n\n",
            i % 60
        ));
    }
    out.into_bytes()
}

#[test]
fn core_share_of_100k_files() {
    let output = synthetic_listing();
    let started = Instant::now();
    let parsed = listing::parse(&output).unwrap();
    let parse = started.elapsed();
    let tree = Tree::build(&parsed, "");
    let build = started.elapsed() - parse;
    let flat = tree.node(NodeId::ROOT).children[0];
    let ids = tree.list(flat, Sort::default(), None, MacFiles::Hide);
    let rows = tree.rows(flat, &ids[..100]);
    let total = started.elapsed();
    println!(
        "parse {parse:?}, tree {build:?}, sort + first page {:?}",
        total - parse - build
    );
    assert_eq!(ids.len(), FILES);
    assert_eq!(rows[2].name, "Fichier n°2 été.txt", "natural order");
    budget("core: parse + tree + sorted first page", total, 500);

    let started = Instant::now();
    let by_size = tree.list(
        flat,
        Sort {
            key: SortKey::Size,
            descending: true,
        },
        None,
        MacFiles::Hide,
    );
    budget("re-sort by size", started.elapsed(), 200);
    assert_eq!(tree.node(by_size[0]).size, Some(FILES as u64 - 1));

    let started = Instant::now();
    let found = tree.list(
        NodeId::ROOT,
        Sort::default(),
        Some("n°9999"),
        MacFiles::Hide,
    );
    budget("recursive search", started.elapsed(), 200);
    assert_eq!(found.len(), 11, "9999 and 99990..=99999");
}

#[tokio::test]
async fn open_a_real_100k_zip() {
    let sb = Sandbox::new();
    let entries: Vec<ZipEntry> = (0..FILES)
        .map(|i| ZipEntry::file(format!("flat/f{i}.txt"), "x").utf8())
        .collect();
    std::fs::write(sb.input().join("big.zip"), common::zip::write(&entries)).unwrap();
    let scratch = sb.root.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let engine = Engine::new(common::seven_zip(), scratch);

    let started = Instant::now();
    let Ok(Opened::Open(archive)) =
        Archive::open(&engine, &sb.input().join("big.zip"), None, None).await
    else {
        panic!("open failed");
    };
    let flat = archive.tree.node(NodeId::ROOT).children[0];
    let ids = archive
        .tree
        .list(flat, Sort::default(), None, MacFiles::Hide);
    let _first_page = archive.tree.rows(flat, &ids[..100]);
    assert_eq!(ids.len(), FILES);
    // 7zz listing included; the UI's own share comes on top (step 4)
    budget(
        "7zz + core, 100k-entry ZIP to first page",
        started.elapsed(),
        1500,
    );
}
