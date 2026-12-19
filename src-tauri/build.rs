//! 1. Tauri: every app command needs an explicit `allow-<command>` permission.
//! 2. Locales: the UI's `src/i18n/locales/*.json` also feed the native menus, so
//!    adding a language is one JSON file. The `menu.*`, `native.*` (other
//!    native UI, such as panel titles) and `language.name` keys are embedded
//!    into `$OUT_DIR/locales.rs`.

use std::fmt::Write as _;
use std::path::Path;

const COMMANDS: &[&str] = &[
    "about",
    "preferences",
    "pick_archive",
    "archive_state",
    "open_view",
    "view_rows",
    "extract",
    "open_entry",
    "unlock",
    "set_layout",
    "folders",
    "inspect",
    "preview",
    "thumbnail",
    "resolve_conflict",
    "cancel_job",
    "reveal_job",
    "pick_sources",
    "change_create_folder",
    "create_archive",
    "open_job",
    "update_state",
    "install_update",
    "restart_to_update",
    "update_notes",
];

fn main() {
    embed_locales();
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}

fn embed_locales() {
    let dir = Path::new("../src/i18n/locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("src/i18n/locales")
        .map(|e| e.expect("locale entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();

    let mut out = String::from("pub static LOCALES: &[Locale] = &[\n");
    for path in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let code = path
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("locale file name");
        let text = std::fs::read_to_string(path).expect("locale file");
        let json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let name = json
            .get("language.name")
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| panic!("{}: missing \"language.name\"", path.display()));
        write!(
            out,
            "    Locale {{ code: {code:?}, name: {name:?}, menu: &["
        )
        .unwrap();
        for (key, value) in json
            .iter()
            .filter(|(k, _)| k.starts_with("menu.") || k.starts_with("native."))
        {
            let value = value
                .as_str()
                .unwrap_or_else(|| panic!("{}: {key} is not a string", path.display()));
            write!(out, "({key:?}, {value:?}), ").unwrap();
        }
        out.push_str("] },\n");
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(dest, out).expect("write locales.rs");
}
