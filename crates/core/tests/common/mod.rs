//! Shared helpers for the engine validation suite: locating the pinned 7zz,
//! running it the way Furozip will (stdin always closed after the optional
//! password, minimal environment), isolated sandboxes, and raw ZIP / TAR
//! writers able to produce hostile or legacy archives byte for byte.
#![allow(dead_code)] // each test crate uses a different subset

pub mod sandbox;
pub mod tar;
pub mod zip;

pub use sandbox::Sandbox;

use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Rust target triple of the host running the tests, as used by the sidecar file name.
pub fn host_triple() -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "aarch64-unknown-linux-gnu"
    } else {
        panic!("unsupported test host")
    }
}

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// The pinned 7zz: `FUROZIP_7ZZ` if set, else the sidecar installed by scripts/fetch-7zz.sh.
pub fn seven_zip() -> PathBuf {
    if let Some(path) = std::env::var_os("FUROZIP_7ZZ") {
        return PathBuf::from(path);
    }
    let path = workspace_root().join(format!("src-tauri/binaries/7zz-{}", host_triple()));
    assert!(
        path.is_file(),
        "7zz not found at {}: run scripts/fetch-7zz.sh first",
        path.display()
    );
    path
}

/// Reads `key = "value"` from a table of sidecar/7zz.toml ("" = top level).
pub fn lock_field(table: &str, key: &str) -> String {
    let text = std::fs::read_to_string(workspace_root().join("sidecar/7zz.toml")).unwrap();
    let mut current = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name.to_owned();
        } else if current == table
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return v.trim().trim_matches('"').to_owned();
        }
    }
    panic!("{key} not found in [{table}] of sidecar/7zz.toml")
}

/// UTF-8 locale that exists on the platform. A GUI app started from the
/// Finder has no LANG at all, so Furozip sets one explicitly.
pub fn utf8_locale() -> &'static str {
    if cfg!(target_os = "macos") {
        "en_US.UTF-8"
    } else {
        "C.UTF-8"
    }
}

/// What the child sees on stdin. Furozip always closes stdin, right away or
/// right after writing the password line, so a prompt can never hang.
#[derive(Clone, Copy)]
pub enum Input<'a> {
    Closed,
    Password(&'a str),
}

/// Environment given to 7zz.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Env {
    /// Cleared environment plus a UTF-8 locale: what Furozip will use.
    Furozip,
    /// Cleared environment, no locale at all: an app launched from the Finder.
    Empty,
}

pub struct Run {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Run {
    pub fn out(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
    pub fn err(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
    /// stdout and stderr together, for "does this text appear anywhere" checks.
    pub fn all(&self) -> String {
        format!("{}\n{}", self.out(), self.err())
    }
    /// Values of every `key = value` line of a `-slt` listing, in order.
    pub fn slt(&self, key: &str) -> Vec<String> {
        let prefix = format!("{key} = ");
        self.out()
            .lines()
            .filter_map(|l| l.strip_prefix(&prefix).map(str::to_owned))
            .collect()
    }
    /// Raw bytes of every `Path = ` value of a `-slt` listing, after the archive's own line.
    pub fn slt_paths_raw(&self) -> Vec<Vec<u8>> {
        let mut paths: Vec<Vec<u8>> = self
            .stdout
            .split(|b| *b == b'\n')
            .filter_map(|l| l.strip_prefix(b"Path = ").map(<[u8]>::to_vec))
            .collect();
        if !paths.is_empty() {
            paths.remove(0); // the archive itself
        }
        paths
    }
    #[track_caller]
    pub fn assert_code(self, code: i32) -> Self {
        assert_eq!(
            self.code,
            code,
            "unexpected exit code\n--- stdout\n{}\n--- stderr\n{}",
            self.out(),
            self.err()
        );
        self
    }
}

pub fn command(cwd: &Path, env: Env) -> Command {
    let mut cmd = Command::new(seven_zip());
    cmd.current_dir(cwd).env_clear();
    if env == Env::Furozip {
        cmd.env("LC_ALL", utf8_locale());
    }
    cmd
}

/// Spawns 7zz with piped stdio and feeds `input`, then closes stdin.
pub fn spawn<I, S>(cwd: &Path, env: Env, args: I, input: Input) -> Child
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut child = command(cwd, env)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn 7zz");
    let mut stdin = child.stdin.take().unwrap();
    if let Input::Password(password) = input {
        // 7zz may exit before reading (e.g. bad switches): a broken pipe is not a test failure
        let line = format!("{password}\n");
        if let Err(e) = stdin.write_all(line.as_bytes()) {
            assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
        }
    }
    drop(stdin);
    child
}

pub fn run_env<I, S>(cwd: &Path, env: Env, args: I, input: Input) -> Run
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = spawn(cwd, env, args, input).wait_with_output().unwrap();
    Run {
        code: output.status.code().unwrap_or(-1),
        stdout: output.stdout,
        stderr: output.stderr,
    }
}

pub fn run<I, S>(cwd: &Path, args: I, input: Input) -> Run
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_env(cwd, Env::Furozip, args, input)
}

/// Removes the backspace / carriage-return redraws of `-bsp1` and returns the
/// distinct non-empty progress lines, in order.
pub fn progress_lines(raw: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(raw).replace(['\u{8}', '\r'], "\n");
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if lines.last().map(String::as_str) != Some(line) {
            lines.push(line.to_owned());
        }
    }
    lines
}

/// Percentage at the start of a progress line ("42% 3 - name" -> 42).
pub fn percent(line: &str) -> Option<u32> {
    line.split_once('%')
        .and_then(|(n, _)| n.trim().parse().ok())
}

/// Reads a child's stdout until `pred` accepts the accumulated bytes.
pub fn read_until(child: &mut Child, mut pred: impl FnMut(&[u8]) -> bool) -> Vec<u8> {
    let stdout = child.stdout.as_mut().unwrap();
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = stdout.read(&mut buf).unwrap();
        if n == 0 {
            return seen;
        }
        seen.extend_from_slice(&buf[..n]);
        if pred(&seen) {
            return seen;
        }
    }
}

/// Every regular file and symlink under `dir`, as sorted relative paths.
pub fn tree(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            let rel = entry
                .path()
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if kind.is_dir() {
                walk(base, &entry.path(), out);
            } else {
                out.push(rel);
            }
        }
    }
    let mut out = Vec::new();
    if dir.exists() {
        walk(dir, dir, &mut out);
    }
    out.sort();
    out
}

/// Like [`tree`], but with the exact bytes of each relative path.
pub fn tree_raw(dir: &Path) -> Vec<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt;
    fn walk(base: &Path, dir: &Path, out: &mut Vec<Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                walk(base, &entry.path(), out);
            } else {
                let path = entry.path();
                out.push(
                    path.strip_prefix(base)
                        .unwrap()
                        .as_os_str()
                        .as_bytes()
                        .to_vec(),
                );
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Pseudo-random, incompressible bytes without pulling in a RNG crate.
pub fn noise(len: usize, mut seed: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + 8);
    while out.len() < len {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        out.extend_from_slice(&seed.to_le_bytes());
    }
    out.truncate(len);
    out
}
