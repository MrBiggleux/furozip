//! Browse an archive from the terminal with the same core the app uses.
//!
//! ```bash
//! cargo run -p furozip-core --example browse -- archive.zip
//! cargo run -p furozip-core --example browse -- archive.7z --dir docs/2024 --sort size --desc
//! cargo run -p furozip-core --example browse -- archive.rar --find rapport
//! printf '%s\n' 'secret' | cargo run -p furozip-core --example browse -- locked.7z --password-stdin
//! ```
//!
//! 7zz comes from `FUROZIP_7ZZ`, or from `src-tauri/binaries/7zz-<host triple>`
//! (installed by `scripts/fetch-7zz.sh`).

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use furozip_core::archive::{Archive, Opened};
use furozip_core::engine::Engine;
use furozip_core::secret::Password;
use furozip_core::tree::{MacFiles, NodeId, RowKind, Sort, SortKey, Tree};

const USAGE: &str = "usage: browse <archive> [--dir a/b] [--find text] \
[--sort name|size|packed|modified] [--desc] [--limit N] [--password-stdin]";

struct Args {
    archive: PathBuf,
    dir: Option<String>,
    find: Option<String>,
    sort: Sort,
    limit: usize,
    password_stdin: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args_os().skip(1);
    let mut archive = None;
    let mut args = Args {
        archive: PathBuf::new(),
        dir: None,
        find: None,
        sort: Sort::default(),
        limit: 50,
        password_stdin: false,
    };
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .and_then(|v| v.into_string().ok())
                .ok_or(format!("{name} needs a value"))
        };
        match arg.to_str() {
            Some("--dir") => args.dir = Some(value("--dir")?),
            Some("--find") => args.find = Some(value("--find")?),
            Some("--sort") => {
                args.sort.key = match value("--sort")?.as_str() {
                    "name" => SortKey::Name,
                    "size" => SortKey::Size,
                    "packed" => SortKey::Packed,
                    "modified" => SortKey::Modified,
                    other => return Err(format!("unknown sort key {other}")),
                }
            }
            Some("--desc") => args.sort.descending = true,
            Some("--limit") => {
                args.limit = value("--limit")?
                    .parse()
                    .map_err(|_| "--limit needs a number")?
            }
            Some("--password-stdin") => args.password_stdin = true,
            Some("-h" | "--help") => return Err(String::new()),
            _ if archive.is_none() => archive = Some(PathBuf::from(arg)),
            _ => return Err(format!("unexpected argument {}", arg.to_string_lossy())),
        }
    }
    args.archive = archive.ok_or("missing archive")?;
    Ok(args)
}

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

fn read_password() -> Result<Password, String> {
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let trimmed = line.trim_end_matches(['\n', '\r']).to_owned();
    zeroize::Zeroize::zeroize(&mut line);
    Password::new(trimmed).map_err(|e| format!("{e}"))
}

/// Follow display names from the root: `docs/2024`.
fn find_dir(tree: &Tree, path: &str) -> Option<NodeId> {
    let mut cur = NodeId::ROOT;
    for part in path.split('/').filter(|p| !p.is_empty()) {
        cur = *tree
            .node(cur)
            .children
            .iter()
            .find(|&&c| &*tree.node(c).name == part)?;
    }
    Some(cur)
}

fn human(bytes: Option<u64>) -> String {
    let Some(mut value) = bytes.map(|b| b as f64) else {
        return "-".into();
    };
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if value < 1000.0 || unit == "TB" {
            return if unit == "B" {
                format!("{value} {unit}")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1000.0;
    }
    unreachable!()
}

/// Wall-clock seconds (as listed by 7zz) to `YYYY-MM-DD HH:MM`.
fn date(secs: Option<i64>) -> String {
    let Some(secs) = secs else { return "-".into() };
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // civil_from_days, Howard Hinnant
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60
    )
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            if !message.is_empty() {
                eprintln!("{message}");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match browse(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn browse(args: Args) -> Result<(), String> {
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let engine = Engine::new(seven_zip(), scratch.path());
    let password = if args.password_stdin {
        Some(read_password()?)
    } else {
        None
    };

    let started = Instant::now();
    let mut opened = Archive::open(&engine, &args.archive, None, None).await;
    if let (Ok(Opened::Locked), Some(password)) = (&opened, &password) {
        println!("names hidden: unlocking with the password");
        opened = Archive::open(&engine, &args.archive, Some(password), None).await;
    }
    let archive = match opened
        .map_err(|e| format!("{e} ({})", serde_json::to_string(&e).unwrap_or_default()))?
    {
        Opened::Open(archive) => archive,
        Opened::Locked => {
            return Err("names are hidden: pass the password with --password-stdin".into());
        }
    };
    let elapsed = started.elapsed();

    let summary = archive.summary();
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).unwrap_or_default()
    );
    println!("opened in {elapsed:?} ({} nodes)", archive.tree.len());
    if let Some(warning) = &archive.warning {
        println!("7zz warning: {warning}");
    }
    for entry in &summary.unsafe_entries {
        println!("UNSAFE {:?}: {}", entry.reason, entry.path);
    }

    let tree = &archive.tree;
    let dir = match &args.dir {
        Some(path) => find_dir(tree, path).ok_or(format!("no folder {path}"))?,
        None => NodeId::ROOT,
    };
    // the root has no name of its own: the UI shows the archive's
    let crumbs: Vec<String> = tree
        .breadcrumb(dir)
        .into_iter()
        .map(|c| {
            if c.id == NodeId::ROOT {
                archive.name.clone()
            } else {
                c.name
            }
        })
        .collect();
    println!("\n{}", crumbs.join(" › "));

    let ids = tree.list(dir, args.sort, args.find.as_deref(), MacFiles::Hide);
    let shown = &ids[..ids.len().min(args.limit)];
    for row in tree.rows(dir, shown) {
        let kind = match row.kind {
            RowKind::Dir => "d",
            RowKind::Link => "l",
            RowKind::File => " ",
        };
        let lock = if row.encrypted { "🔒" } else { "  " };
        let location = row
            .location
            .map(|l| format!("   [{l}]"))
            .unwrap_or_default();
        println!(
            "{kind} {lock} {:>10} {:>10}  {}  {}{location}",
            human(row.size),
            human(row.packed),
            date(row.modified),
            row.name
        );
    }
    if ids.len() > shown.len() {
        println!("… {} more (--limit)", ids.len() - shown.len());
    }
    Ok(())
}
