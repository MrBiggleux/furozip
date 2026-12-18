//! Test archives for the manual checks of TESTING.md.
//!
//! ```bash
//! cargo run --release -p furozip-core --example gen_fixtures -- ~/Desktop/furozip-fixtures
//! ```
//!
//! - `100k-nested.zip`: 100 folders × 1 000 files, accented names (ZIP64, made by 7zz)
//! - `100k-flat.7z`: 100 000 files in one folder, the worst case for one view
//!
//! The files are written to a temporary folder next to the output, archived by
//! the pinned 7zz (`FUROZIP_7ZZ` or `src-tauri/binaries/7zz-<triple>`), then removed.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const FOLDERS: usize = 100;
const PER_FOLDER: usize = 1_000;

fn seven_zip() -> PathBuf {
    if let Some(path) = std::env::var_os("FUROZIP_7ZZ") {
        return path.into();
    }
    let triple = if cfg!(target_os = "macos") {
        "aarch64-apple-darwin"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../src-tauri/binaries/7zz-{triple}"))
}

fn archive(out: &Path, name: &str, kind: &str, source: &Path) {
    let target = out.join(name);
    let _ = std::fs::remove_file(&target);
    let started = Instant::now();
    let status = Command::new(seven_zip())
        .args(["a", "-bso0", "-bsp0", "-mx=1", &format!("-t{kind}")])
        .arg(&target)
        .arg(".")
        .current_dir(source)
        .status()
        .expect("run 7zz");
    assert!(status.success(), "7zz failed for {name}");
    println!("{} ({:?})", target.display(), started.elapsed());
}

fn main() {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: gen_fixtures <output folder>"),
    );
    std::fs::create_dir_all(&out).unwrap();
    let work = tempfile::tempdir_in(&out).unwrap();

    let nested = work.path().join("nested");
    for f in 0..FOLDERS {
        let dir = nested.join(format!("Dossier {f:03}"));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..PER_FOLDER {
            std::fs::write(
                dir.join(format!("fichier {i:04} été.txt")),
                format!("{f}/{i}\n"),
            )
            .unwrap();
        }
    }
    archive(&out, "100k-nested.zip", "zip", &nested);

    let flat = work.path().join("flat");
    std::fs::create_dir_all(&flat).unwrap();
    for i in 0..FOLDERS * PER_FOLDER {
        std::fs::write(flat.join(format!("élément {i:06}.txt")), format!("{i}\n")).unwrap();
    }
    archive(&out, "100k-flat.7z", "7z", &flat);
}
