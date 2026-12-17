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

## Step 2: Rust core (macOS)

- [ ] `cargo test -p furozip-core` passes.
- [ ] `cargo test --release -p furozip-core --test core_perf -- --nocapture`: the
      "core: parse + tree + sorted first page" line stays under 500 ms; note the
      "7zz + core, 100k-entry ZIP" time.
- [ ] `cargo run -p furozip-core --example browse -- <archive>` on your own
      archives: ZIP, 7z, TAR.GZ, RAR, ISO, DMG. The format, sizes, dates and
      accented names look right; `--dir a/b`, `--find`, `--sort size --desc` work.
- [ ] A 7z with hidden names: without `--password-stdin` it says the names are
      hidden; `printf '%s\n' 'pw' | … --password-stdin` lists it; a wrong password
      prints `wrongPasswordOrCorrupt`.
- [ ] A ZIP made with the macOS Finder ("Compress") and an old Windows ZIP with
      accents: names readable, no `__MACOSX` surprise in the counts.

## Step 3: window, themes, languages, About (macOS)

- [ ] `npm install && npm run tauri dev` opens one Furozip window: icon, "Aucune archive
      ouverte" (or English on an English system), a short settle animation.
- [ ] Présentation › Apparence: Claire / Sombre switch at once; "Utiliser le réglage du
      système" follows System Settings › Appearance live.
- [ ] Présentation › Langue: English / Français switch the window and the menu bar at
      once; "Langue du système" goes back to the system language.
- [ ] Quit and relaunch: appearance and language are kept.
- [ ] Furozip › À propos: version, "7-Zip 26.06", both licenses unfold; Escape, the
      Close button and Tab / Shift-Tab work without the mouse.
- [ ] System Settings › Accessibility › Display › Reduce motion: the animations become
      plain fades.
- [ ] While the app runs, `ls -ld "$TMPDIR/io.github.mrbiggleux.furozip"` shows `drwx------`;
      a file dropped there is gone after Cmd-Q, and after a relaunch following
      `kill -9` of the app.
- [ ] Web Inspector (right click › Inspect Element in dev): no CSP error in the console.

Last run: 2026-12-17, Apple Silicon, macOS, Node 26, Rust 1.100: window and welcome
text, appearance and language (system and overridden), both kept after a relaunch,
About with both licenses, no console error: OK. Icon: the knot did not stand out and
the drawing sat low; redrawn (knot outlined and lighter, content centred).
Then: About fully usable with the keyboard (Esc, Tab, Shift-Tab, Enter/Space on a
license), Reduce motion fine, private folder `drwx------` while running, emptied by
Cmd-Q (marker file gone) and at the next launch after the process was killed.

## Step 4: opening and browsing (macOS)

Make the test archives once:
`cargo run --release -p furozip-core --example gen_fixtures -- ~/Desktop/furozip-fixtures`
(`100k-nested.zip`: 100 folders of 1 000 files; `100k-flat.7z`: 100 000 files in one folder).

- [ ] Fichier › Ouvrir… (⌘O) and the welcome button show the open panel; Cancel does
      nothing.
- [ ] `100k-flat.7z`: from the click on Open to the first rows, under 2 s. Scrolling
      is smooth; dragging the scroll bar to the middle shows rows within a blink.
- [ ] Sorting: click Name, Size, Packed, Modified; again to reverse. Folders stay first.
- [ ] `100k-nested.zip`: enter a folder (double-click, Enter, ⌘↓), go back up (⌘↑,
      Backspace, the breadcrumb). The status bar counts items and selection.
- [ ] Keyboard only: ↑ ↓, Shift-↑ ↓, Home, End, Page Up/Down, ⌘A, Escape, ⌘F then
      typing, Escape in the search field, Tab between toolbar and list.
- [ ] Search "0999 ete" at the root: 100 results with the Dossier column, accents and
      case ignored; inside a folder, only that folder is searched.
- [ ] Drag an archive over the window: the « Déposez pour ouvrir » frame; dropping opens
      it. Dropping a non-archive shows « Impossible d’ouvrir … » with a reason.
- [ ] Open another archive while one is shown: it replaces it.
- [ ] Your own archives: ZIP from the Finder, old Windows ZIP with accents, 7z, RAR,
      TAR.GZ, ISO, DMG. Names, sizes and dates match what the Finder or 7-Zip show.
- [ ] A 7z with hidden names shows « … est protégée »; a ZIP with a password but
      visible names opens, with a lock on encrypted files.
- [ ] Double-click in the Finder (needs a bundle: `npx tauri build --debug --bundles app`,
      then the app in `target/debug/bundle/macos`): Open With lists Furozip for .zip,
      .7z, .rar, .tar.gz…; for .dmg and .iso it is offered but never the default.

## Acceptance criteria (V1)

| Criterion | Where it is verified |
|---|---|
| Password absent from processes, logs and disk | engine: never in argv (`engine_password`); app: step 6 checks below |
| No hostile archive writes outside the destination | engine: `engine_hostile`; app: step 5 |
| No partial file after cancellation | engine shows 7zz leaves them (`cancel_with_*`); app: step 5 |
| 100k files displayed in under 2 s | core share < 500 ms (`core_perf`, release); app: step 4 checks above |
| No name visible before the password when hidden | core: `hidden_names_lock_then_unlock_with_retry`; app: step 6 |
| Retry possible without reopening | core: same test (open again with another password); app: step 6 |
| Accented names intact after create + extract | engine: `accented_names_round_trip_byte_for_byte`; app: step 7 |
| Temp folder empty after close and after a crash | core: `temp::tests`; app: step 3 checks above |
| Everything else | added as the steps land |
