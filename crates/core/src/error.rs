//! The one error type that crosses into the UI.
//!
//! Serialised with a `kind` tag so the front end can match on it exhaustively
//! and pick a translated message. Details are for logs and support: they may
//! hold entry names, never a password.

use serde::Serialize;

use crate::safety::UnsafeEntry;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error, ts_rs::TS)]
#[ts(export)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AppError {
    /// 7zz refused the password. For hidden names this cannot be told apart
    /// from a damaged header (docs/engine.md, row 13).
    #[error("wrong password or damaged archive")]
    WrongPasswordOrCorrupt,

    /// Not an archive, truncated, or damaged beyond reading.
    #[error("unreadable archive: {detail}")]
    Unreadable { detail: String },

    /// Moved, renamed or deleted: since it was opened, or before.
    #[error("the archive is gone: {name}")]
    ArchiveMissing { name: String },

    /// Replaced or modified by something else since it was opened: what the
    /// window shows is no longer what the file holds.
    #[error("the archive changed: {name}")]
    ArchiveChanged { name: String },

    /// Renaming or creating: another item of the folder has this name.
    #[error("name taken: {name}")]
    NameTaken { name: String },

    /// Empty, `.`, `..`, with a slash or a control character, or too long.
    #[error("unusable name")]
    InvalidName,

    /// Moving a folder into itself, or into a folder it holds.
    #[error("moved into itself: {name}")]
    IntoItself { name: String },

    /// The clipboard holds no file, and nothing was cut.
    #[error("nothing to paste")]
    NothingToPaste,

    #[error("unsupported archive type")]
    Unsupported,

    #[error("not enough space: {needed} bytes needed, {available} available")]
    NotEnoughSpace { needed: u64, available: u64 },

    /// The archive tries to write outside its destination. Nothing was extracted.
    #[error("unsafe entries: {}", entries.len())]
    UnsafeEntries { entries: Vec<UnsafeEntry> },

    /// The entries to extract are encrypted and no password was given.
    #[error("password required")]
    PasswordRequired,

    /// A password 7zz cannot use: line breaks, or non-ASCII for ZIP.
    #[error("unusable password")]
    InvalidPassword,

    /// Creating: these files or folders could not be read (gone, no
    /// permission). No archive was written.
    #[error("unreadable sources: {}", names.join(", "))]
    SourcesUnreadable { names: Vec<String> },

    #[error("cancelled")]
    Cancelled,

    /// Any other 7zz failure, with its exit code and last error lines.
    #[error("7zz exit {code}: {detail}")]
    Engine { code: i32, detail: String },

    #[error("{op}: {detail}")]
    Io { op: String, detail: String },
}

impl AppError {
    pub fn io(op: impl Into<String>, err: impl std::fmt::Display) -> Self {
        AppError::Io {
            op: op.into(),
            detail: err.to_string(),
        }
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialises_with_a_kind_tag() {
        let json = serde_json::to_string(&AppError::NotEnoughSpace {
            needed: 10,
            available: 3,
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"kind":"notEnoughSpace","needed":10,"available":3}"#
        );
        let json = serde_json::to_string(&AppError::WrongPasswordOrCorrupt).unwrap();
        assert_eq!(json, r#"{"kind":"wrongPasswordOrCorrupt"}"#);
    }
}
