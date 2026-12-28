//! Runs the pinned 7zz.
//!
//! Every run:
//! - clears the environment and sets a UTF-8 locale (a Finder-launched app has none);
//! - writes the password, if any, as a stdin line (twice when rewriting a 7z
//!   whose names are hidden), then **always closes stdin**,
//!   so an unexpected prompt fails at once instead of hanging (docs/engine.md);
//! - reads stdout and stderr concurrently, parsing `-bsp1` progress on the fly;
//! - can be cancelled: the process (and the other end of a pipeline) is
//!   killed and reaped before returning. 7zz leaves partial files behind,
//!   which is why extraction always targets a staging directory.

mod diagnose;
mod progress;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
pub use tokio_util::sync::CancellationToken;

pub use diagnose::{Status, diagnose};
pub use progress::{Progress, ProgressParser};

use crate::error::{AppError, Result};
use crate::secret::Password;

pub struct Engine {
    exe: PathBuf,
    scratch: PathBuf,
}

/// Optional parts of a run.
#[derive(Default)]
pub struct RunOptions<'a> {
    pub password: Option<&'a Password>,
    /// Feed this run's stdin with `7zz x -so <archive>`: how compressed tarballs
    /// are traversed (`-ttar.gzip` is not implemented by 7zz). No password then.
    pub piped_from: Option<&'a Path>,
    pub progress: Option<&'a mut (dyn FnMut(Progress) + Send)>,
    pub cancel: Option<&'a CancellationToken>,
    /// Keep at most this many bytes of stdout, then close the pipe: 7zz stops
    /// on the broken pipe. For previews, whatever size the archive claims.
    pub stdout_limit: Option<usize>,
    /// Feed this run's stdin with another 7zz run (these arguments) that
    /// writes an archive to its stdout: how tarballs are compressed. Its
    /// `-bsp2` progress, on stderr, is the one reported. No password then.
    pub produced_by: Option<&'a [OsString]>,
    /// Run from this folder: names given relative to it are stored as given
    /// (adding to an archive).
    pub cwd: Option<&'a Path>,
    /// Write the password line this many times (0 counts as 1): a 7z whose
    /// names are hidden asks once to be read, and once more to be rewritten.
    pub password_lines: usize,
}

#[derive(Debug)]
pub struct Output {
    pub status: Status,
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
    /// Piped runs: the decompressing side failed, so the source is damaged
    /// (`status` is then `Unreadable`, whatever the tar side said).
    pub upstream_failed: bool,
    /// `stdout_limit` was reached: `stdout` is cut there, and `status` is `Ok`
    /// (7zz's own complaint about the closed pipe means nothing).
    pub truncated: bool,
    /// The other run of a pipeline, its progress removed: where a producer
    /// names the files it could not read.
    pub upstream_stderr: String,
}

/// A list file for `@file` / `-x@file`, deleted when dropped.
pub struct ListFile(tempfile::NamedTempFile);

impl ListFile {
    /// `@<path>` to pass to 7zz (with `-scsUTF-8`).
    pub fn include_arg(&self) -> OsString {
        let mut arg = OsString::from("@");
        arg.push(self.0.path());
        arg
    }

    /// `-x@<path>`.
    pub fn exclude_arg(&self) -> OsString {
        let mut arg = OsString::from("-x@");
        arg.push(self.0.path());
        arg
    }

    /// `-xr@<path>`: the names are left out at every depth.
    pub fn exclude_recursive_arg(&self) -> OsString {
        let mut arg = OsString::from("-xr@");
        arg.push(self.0.path());
        arg
    }
}

impl Engine {
    /// `exe`: the 7zz binary. `scratch`: a private directory for list files.
    pub fn new(exe: impl Into<PathBuf>, scratch: impl Into<PathBuf>) -> Self {
        Engine {
            exe: exe.into(),
            scratch: scratch.into(),
        }
    }

    pub fn exe(&self) -> &Path {
        &self.exe
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.exe);
        cmd.env_clear()
            .env(
                "LC_ALL",
                if cfg!(target_os = "macos") {
                    "en_US.UTF-8"
                } else {
                    "C.UTF-8"
                },
            )
            .kill_on_drop(true);
        cmd
    }

    /// "26.06", read from the `7zz i` banner.
    pub async fn version(&self) -> Result<String> {
        let out = self.run(["i"], RunOptions::default()).await?;
        let text = String::from_utf8_lossy(&out.stdout);
        text.lines()
            .find_map(|l| l.trim().strip_prefix("7-Zip (z) "))
            .and_then(|rest| rest.split_whitespace().next())
            .map(str::to_owned)
            .ok_or_else(|| AppError::Engine {
                code: out.code,
                detail: "no version banner".into(),
            })
    }

    /// Writes names, one per line, for `@file` arguments. Names containing a line
    /// break cannot be listed (such archives are refused by `safety` anyway).
    ///
    /// 7zz trims each line, then removes the quotes around it: a name that
    /// starts or ends with a space or a quote is quoted, to be read whole.
    pub fn list_file<'n>(&self, names: impl IntoIterator<Item = &'n [u8]>) -> Result<ListFile> {
        use std::io::Write;
        let mut file = tempfile::Builder::new()
            .prefix("list-")
            .tempfile_in(&self.scratch)
            .map_err(|e| AppError::io("list file", e))?;
        for name in names {
            if name.contains(&b'\n') {
                return Err(AppError::io("list file", "name with a line break"));
            }
            let edge = |b: Option<&u8>| matches!(b, Some(b' ' | b'\t' | b'\r' | b'"'));
            let quote: &[u8] = if edge(name.first()) || edge(name.last()) {
                b"\""
            } else {
                b""
            };
            [quote, name, quote, b"\n"]
                .iter()
                .try_for_each(|part| file.write_all(part))
                .map_err(|e| AppError::io("list file", e))?;
        }
        file.flush().map_err(|e| AppError::io("list file", e))?;
        Ok(ListFile(file))
    }

    pub async fn run<I, S>(&self, args: I, mut opts: RunOptions<'_>) -> Result<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let io = |e: std::io::Error| AppError::io("7zz", e);
        let mut cmd = self.command();
        cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(dir) = opts.cwd {
            cmd.current_dir(dir);
        }

        let mut outer: Option<Child> = None;
        let upstream = match (opts.piped_from, opts.produced_by) {
            (Some(source), _) => {
                let mut decompress = self.command();
                decompress
                    .args(["x", "-so", "-bsp0", "-bse2", "--"])
                    .arg(source);
                Some(decompress)
            }
            (None, Some(args)) => {
                let mut produce = self.command();
                produce.args(args);
                Some(produce)
            }
            (None, None) => None,
        };
        if let Some(mut upstream) = upstream {
            debug_assert!(
                opts.password.is_none(),
                "a piped run has no stdin for a password"
            );
            upstream
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = upstream.spawn().map_err(io)?;
            drop(upstream);
            let pipe: Stdio = child
                .stdout
                .take()
                .expect("piped stdout")
                .try_into()
                .map_err(io)?;
            cmd.stdin(pipe);
            outer = Some(child);
        } else {
            cmd.stdin(Stdio::piped());
        }

        let mut child = cmd.spawn().map_err(io)?;
        // The command still holds our copy of the pipe from the decompressor:
        // closed now, so the decompressor sees a broken pipe if this side stops
        // reading early (`stdout_limit`) instead of waiting forever.
        drop(cmd);
        if let Some(mut stdin) = child.stdin.take() {
            if let Some(password) = opts.password {
                let line = password.stdin_line();
                for _ in 0..opts.password_lines.max(1) {
                    // 7zz may exit before reading (bad switches): not our failure to report
                    if let Err(e) = stdin.write_all(&line).await {
                        if e.kind() == std::io::ErrorKind::BrokenPipe {
                            break;
                        }
                        return Err(io(e));
                    }
                }
            }
            drop(stdin); // always closed: a prompt can never wait for input
        }

        let stdout = child.stdout.take().expect("piped stdout");
        let limit = opts.stdout_limit.unwrap_or(usize::MAX);
        let mut stderr = child.stderr.take().expect("piped stderr");
        let mut outer_stderr = outer.as_mut().and_then(|o| o.stderr.take());
        // a producer knows how far it is; the compressor reading it does not
        let (progress, outer_progress) = match opts.produced_by {
            Some(_) => (None, opts.progress.take()),
            None => (opts.progress.take(), None),
        };

        let finished = {
            let work = async {
                let read_out = async move {
                    let mut stdout = stdout;
                    let mut all = Vec::new();
                    let mut chunk = vec![0u8; 64 * 1024];
                    let mut parser = ProgressParser::default();
                    let mut progress = progress;
                    let mut truncated = false;
                    loop {
                        let n = stdout.read(&mut chunk).await?;
                        if n == 0 {
                            break;
                        }
                        if let Some(cb) = progress.as_deref_mut() {
                            parser.feed(&chunk[..n], &mut *cb);
                        }
                        all.extend_from_slice(&chunk[..n]);
                        if all.len() > limit {
                            all.truncate(limit);
                            truncated = true;
                            break; // `stdout` dropped: 7zz gets a broken pipe and exits
                        }
                    }
                    if let Some(cb) = progress {
                        parser.finish(&mut *cb);
                    }
                    Ok::<_, std::io::Error>((all, truncated))
                };
                let read_err = async {
                    let mut all = Vec::new();
                    stderr.read_to_end(&mut all).await?;
                    Ok::<_, std::io::Error>(all)
                };
                let read_outer_err = async move {
                    let mut all = Vec::new();
                    let Some(err) = outer_stderr.as_mut() else {
                        return Ok::<_, std::io::Error>(all);
                    };
                    let mut chunk = vec![0u8; 4096];
                    let mut parser = ProgressParser::default();
                    let mut progress = outer_progress;
                    loop {
                        let n = err.read(&mut chunk).await?;
                        if n == 0 {
                            break;
                        }
                        if let Some(cb) = progress.as_deref_mut() {
                            parser.feed(&chunk[..n], &mut *cb);
                        }
                        all.extend_from_slice(&chunk[..n]);
                    }
                    if let Some(cb) = progress {
                        parser.finish(&mut *cb);
                    }
                    Ok(all)
                };
                let (out, err, outer_err) = tokio::try_join!(read_out, read_err, read_outer_err)?;
                let status = child.wait().await?;
                let outer_status = match outer.as_mut() {
                    Some(o) => Some(o.wait().await?),
                    None => None,
                };
                Ok::<_, std::io::Error>((out, err, status, outer_status, outer_err))
            };
            tokio::pin!(work);
            tokio::select! {
                biased;
                () = cancelled(opts.cancel) => None,
                done = &mut work => Some(done),
            }
        };

        let Some(done) = finished else {
            // kill() also reaps the process
            let _ = child.kill().await;
            if let Some(mut o) = outer {
                let _ = o.kill().await;
            }
            return Err(AppError::Cancelled);
        };
        let ((stdout, truncated), stderr, status, outer_status, outer_err) = done.map_err(io)?;
        let code = status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&stderr).into_owned();
        // progress redraws itself with backspaces: one line per redraw instead
        let upstream_stderr = String::from_utf8_lossy(&outer_err).replace('\u{8}', "\n");
        if truncated {
            return Ok(Output {
                status: Status::Ok,
                code,
                stdout,
                stderr,
                upstream_failed: false,
                truncated,
                upstream_stderr,
            });
        }
        let mut verdict = diagnose(code, &stdout, &stderr);
        let mut upstream_failed = false;
        match (outer_status, opts.produced_by) {
            // A producer's failure or warnings (an unreadable file) come first:
            // the compressor reading it saw nothing wrong.
            (Some(outer), Some(_)) => {
                let upstream = diagnose(outer.code().unwrap_or(-1), b"", &upstream_stderr);
                if upstream != Status::Ok {
                    upstream_failed = !outer.success();
                    verdict = upstream;
                }
            }
            // A damaged tarball shows on the decompressing side; the tar side
            // may succeed or fail confusingly (docs/engine.md, row 25).
            (Some(outer), None) if !outer.success() => {
                upstream_failed = true;
                let detail = upstream_stderr.trim().to_owned();
                verdict = Status::Failed(AppError::Unreadable { detail });
            }
            _ => {}
        }
        Ok(Output {
            status: verdict,
            code,
            stdout,
            stderr,
            upstream_failed,
            truncated,
            upstream_stderr,
        })
    }
}

async fn cancelled(token: Option<&CancellationToken>) {
    match token {
        Some(token) => token.cancelled().await,
        None => std::future::pending().await,
    }
}
