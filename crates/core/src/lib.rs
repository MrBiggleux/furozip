//! Furozip core: everything that decides, independent of Tauri.
//!
//! - [`engine`] runs the pinned 7zz: password on stdin, progress, cancellation;
//! - [`listing`] parses `l -slt`; [`tree`] keeps the archive as an arena and
//!   serves sorted, filtered pages of one folder at a time;
//! - [`safety`] refuses archives that would write outside their destination;
//! - [`archive`] ties them together to open an archive;
//! - [`extract`] writes entries out, through a [`staging`] folder;
//! - [`create`] writes a new archive from files and folders;
//! - [`update`] adds files to an archive, [`edit`] deletes, renames and moves
//!   what it holds; both work on a copy, checked before it replaces the archive;
//! - [`inspect`] describes entries and reads previews into memory;
//! - [`temp`] owns the private temporary folder.
//!
//! Types that cross into the UI derive `ts_rs::TS`: `cargo test` writes their
//! TypeScript form to `src/ipc/bindings/` (see `.cargo/config.toml`).
//!
//! Engine behaviour these modules rely on is documented in `docs/engine.md`.

pub mod archive;
pub mod create;
pub mod edit;
pub mod engine;
pub mod error;
pub mod extract;
pub mod inspect;
pub mod listing;
pub mod names;
mod rewrite;
pub mod safety;
pub mod secret;
pub mod staging;
pub mod tar_headers;
pub mod temp;
pub mod tree;
pub mod update;

pub use error::{AppError, Result};
