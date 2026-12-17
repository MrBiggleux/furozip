//! Furozip core: everything that decides, independent of Tauri.
//!
//! Step 1 only validates the 7zz engine through the integration tests in
//! `tests/`. The engine runner, listing parser, archive tree and safety rules
//! land in step 2; see `docs/engine.md` for the observed engine behaviour
//! they are built on.
