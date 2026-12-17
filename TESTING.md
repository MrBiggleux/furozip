# Manual checks

Automated tests cover what can be scripted (`cargo test --workspace`). This list
holds what needs a person, a real Mac or another machine. It grows with each
development step; every acceptance criterion ends up either here or in a test.

## Step 1: engine validation (macOS, Apple Silicon)

- [ ] `scripts/fetch-7zz.sh` downloads 7-Zip 26.06, verifies both digests and
      installs `src-tauri/binaries/7zz-aarch64-apple-darwin`. A second run says
      "already installed and verified".
- [ ] Corrupt the cached archive (`.cache/7zz/*.tar.xz`, append a byte) and delete the
      installed binary: the script re-downloads; with a wrong `archive_sha256` in
      `sidecar/7zz.toml` it stops with "archive digest mismatch".
- [ ] `cargo test -p furozip-core -- --nocapture` passes, including
      `minimum_macos_is_compatible` (macOS only).
- [ ] In the output, note for docs/engine.md:
      the legacy CP850 line of `zip_with_legacy_code_page_names`,
      the `banner without locale` line, and the `SIGTERM:` line.
- [ ] `codesign -dv src-tauri/binaries/7zz-aarch64-apple-darwin` shows who signed the vendor binary.

Last run: 2026-12-17, Apple Silicon, macOS, Rust 1.100: all tests pass; vendor binary
signed ad hoc (linker-signed, no team). Results in docs/engine.md.

## Acceptance criteria (V1)

| Criterion | Where it is verified |
|---|---|
| Password absent from processes, logs and disk | engine: never in argv (`engine_password`); app: step 6 checks below |
| No hostile archive writes outside the destination | engine: `engine_hostile`; app: step 5 |
| No partial file after cancellation | engine shows 7zz leaves them (`cancel_with_*`); app: step 5 |
| Accented names intact after create + extract | engine: `accented_names_round_trip_byte_for_byte`; app: step 7 |
| Everything else | added as the steps land |
