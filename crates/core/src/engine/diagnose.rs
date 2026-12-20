//! Turns a 7zz exit code and its output into an outcome. Every message
//! matched here was observed and is pinned by a test in `tests/engine_*.rs`;
//! update both together when 7zz is upgraded.

use crate::error::AppError;
use crate::safety::{UnsafeEntry, UnsafeReason};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Exit 1: done, with warnings worth logging.
    Warning(String),
    /// 7zz asked for a password and found stdin closed (exit 255).
    NeedsPassword,
    Failed(AppError),
}

pub fn diagnose(code: i32, stdout: &[u8], stderr: &str) -> Status {
    let stdout = String::from_utf8_lossy(stdout);
    let all = || format!("{stdout}\n{stderr}");
    match code {
        0 => Status::Ok,
        1 => Status::Warning(last_errors(stderr)),
        255 if all().contains("Enter password") => Status::NeedsPassword,
        2 => Status::Failed(classify(&all(), stderr)),
        8 => Status::Failed(AppError::Engine {
            code,
            detail: "out of memory".into(),
        }),
        _ => Status::Failed(AppError::Engine {
            code,
            detail: last_errors(stderr),
        }),
    }
}

fn classify(all: &str, stderr: &str) -> AppError {
    // 7zz's own link check (docs/engine.md, "What 7zz does with hostile
    // entries"): reported as what it is, not as an engine failure
    let dangerous: Vec<UnsafeEntry> = stderr
        .lines()
        .filter_map(|l| l.split_once("Dangerous link path was ignored : "))
        .map(|(_, rest)| UnsafeEntry {
            path: rest.split(" : ").next().unwrap_or(rest).trim().to_owned(),
            reason: UnsafeReason::LinkOutside,
        })
        .collect();
    if !dangerous.is_empty() {
        return AppError::UnsafeEntries { entries: dangerous };
    }
    if all.contains("Wrong password") {
        AppError::WrongPasswordOrCorrupt
    } else if all.contains("Unsupported archive type") || all.contains("E_NOTIMPL") {
        AppError::Unsupported
    } else if all.contains("Cannot open the file as")
        || all.contains("Headers Error")
        || all.contains("Is not archive")
    {
        AppError::Unreadable {
            detail: last_errors(stderr),
        }
    } else if all.contains("E_INVALIDARG") {
        AppError::InvalidPassword
    } else {
        AppError::Engine {
            code: 2,
            detail: last_errors(stderr),
        }
    }
}

/// The last few non-empty stderr lines, for logs.
fn last_errors(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines[lines.len().saturating_sub(4)..].join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observed_outputs() {
        assert_eq!(diagnose(0, b"", ""), Status::Ok);
        assert_eq!(
            diagnose(255, b"\nEnter password:\n", "\nBreak signaled\n"),
            Status::NeedsPassword
        );
        assert_eq!(
            diagnose(
                2,
                b"",
                "ERROR: x.7z : Cannot open encrypted archive. Wrong password?"
            ),
            Status::Failed(AppError::WrongPasswordOrCorrupt)
        );
        assert_eq!(
            diagnose(
                2,
                b"",
                "ERROR: Data Error in encrypted file. Wrong password? : a.txt"
            ),
            Status::Failed(AppError::WrongPasswordOrCorrupt)
        );
        // the same wrong password, when the garbage happens to decompress
        assert_eq!(
            diagnose(
                2,
                b"",
                "ERROR: CRC Failed in encrypted file. Wrong password? : a.txt"
            ),
            Status::Failed(AppError::WrongPasswordOrCorrupt)
        );
        assert!(matches!(
            diagnose(
                2,
                b"",
                "ERROR: x : x\nOpen ERROR: Cannot open the file as [7z] archive"
            ),
            Status::Failed(AppError::Unreadable { .. })
        ));
        assert_eq!(
            diagnose(2, b"", "ERROR: x : opening : E_NOTIMPL : Not implemented"),
            Status::Failed(AppError::Unsupported)
        );
        assert_eq!(
            diagnose(2, b"", "System ERROR:\nE_INVALIDARG : One or more"),
            Status::Failed(AppError::InvalidPassword)
        );
        assert_eq!(
            diagnose(
                2,
                b"",
                "ERROR: Dangerous link path was ignored : docs/sub/l : ../../secret.txt\n"
            ),
            Status::Failed(AppError::UnsafeEntries {
                entries: vec![UnsafeEntry {
                    path: "docs/sub/l".into(),
                    reason: UnsafeReason::LinkOutside
                }]
            })
        );
        // a SIGTERM'd run also says "Break signaled", but without a password prompt
        assert!(matches!(
            diagnose(255, b"", "Break signaled"),
            Status::Failed(AppError::Engine { code: 255, .. })
        ));
    }
}
