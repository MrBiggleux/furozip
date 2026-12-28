# Contributing

Thank you for your interest in Furozip. Bug reports, translations and fixes are
welcome.

- **Bugs and ideas:** open an issue with the matching template.
- **Security problems:** not in an issue, see [SECURITY.md](SECURITY.md).
- **A new language:** copy `src/i18n/locales/en.json` to `<code>.json` and
  translate it; the tests check that no key is missing.

## Pull requests

The README's « Development » section explains how to build and run the app.
Before opening a pull request:

```bash
npm run typecheck && npm test
```

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo test --workspace
```

`cargo test` regenerates the TypeScript types in `src/ipc/bindings`: commit them
with the Rust change. The CI runs the same checks on Linux, then builds the app
on macOS and on Linux (x86-64 and ARM64); the unsigned disk image, AppImages,
`.deb` and `.rpm` can be downloaded from the run's « Artifacts » to try the
change.

On macOS, that disk image has no Developer ID: the first opening is refused.
Open System Settings › Privacy & Security, scroll down to Furozip and choose
« Open Anyway ». Releases are signed and notarized, and open directly.

Keep to the principles in the README: the web view never touches the disk, and
a new command needs its `allow-…` permission in `src-tauri/build.rs` and
`src-tauri/capabilities/main.json`.

By contributing, you agree that your work is released under the GNU GPL,
version 3 or any later version (GPL-3.0-or-later), like the rest of Furozip.
