# 7zz engine: observed behaviour

Furozip delegates all archive work to the official 7-Zip console build (`7zz`),
shipped as a Tauri sidecar. This document records how that binary actually
behaves, as established by the integration tests in `crates/core/tests/`.
The step 2 runner, parser and safety rules are built on it.

Re-run the suite and update this page whenever `sidecar/7zz.toml` changes:

```bash
scripts/fetch-7zz.sh && cargo test -p furozip-core -- --nocapture
```

## Binary

| | |
|---|---|
| Version | 7-Zip 26.06 (2026-11-06) |
| Source | github.com/ip7z/7zip release `26.06`, cross-checked against the SourceForge mirror |
| macOS asset | `7z2606-mac.tar.xz`, SHA-256 `b6f17920…72185dd`; `7zz` SHA-256 `56cf8eb2…6252c60` |
| Architecture | thin Mach-O arm64, `LC_BUILD_VERSION` minos **11.0**, SDK 26.5: fine for our macOS 14 floor |
| Signature | ad hoc, linker-signed, no team identifier (`codesign -dv`): it must be re-signed with our Developer ID at step 9 |
| Formats | `7zz i` lists 7z, zip, tar, gzip, bzip2, xz, zstd, Rar, Rar5, Iso, Udf, Dmg, Hfs, APFS, Cab, Arj, Lzh, Cpio, Xar, Wim… |

Full digests live in `sidecar/7zz.toml`; `engine_binary::binary_digest_matches_lock`
fails if the installed binary differs.

## Results

Status columns: ✅ confirmed · ⚠️ differs from the earlier note, or constrains the design.
"23.01" is the behaviour previously observed on Linux. The macOS column comes from a run on
an Apple Silicon Mac on 2026-12-17 (all tests passing); it adds notes where macOS differs.

| # | Behaviour | 23.01 (Linux) | 26.06 Linux | 26.06 macOS | Test |
|---|---|---|---|---|---|
| 1 | Creation: `a -p` reads the password from stdin, one prompt, no confirmation | yes | ✅ | ✅ | `engine_password::create_7z_with_hidden_names_reads_stdin_once` |
| 2 | Reading (`l`, `t`, `x`): password from stdin | "`-p` without value" | ⚠️ **omit `-p`**: 7zz prompts by itself. A bare `-p` means *empty password* and never prompts | ✅ | `bare_p_on_read_means_empty_password` |
| 3 | `-mhe=on` hides the list; `l -slt` with stdin closed | exit 255 | ✅ exit 255, `Break signaled`, no name leaked | ✅ | `hidden_names_list_with_closed_stdin_is_255_and_leaks_nothing` |
| 4 | Wrong password, hidden names | exit 2, ambiguous | ✅ exit 2, `Cannot open encrypted archive. Wrong password?` | ✅ | `hidden_names_wrong_password_is_2_with_ambiguous_message` |
| 5 | Retry without reopening | — | ✅ each attempt is a separate process | ✅ | `hidden_names_retry_with_right_password_lists` |
| 6 | Wrong password, visible names (7z) | — | ✅ `t`/`x` exit 2, `Data Error in encrypted file. Wrong password? : <entry>`, or `CRC Failed in encrypted file…` when the wrong key's garbage happens to decompress (depends on the random IV) | ✅ | `visible_names_test_and_extract` |
| 7 | ZIP default cipher | ZipCrypto | ✅ `Method = ZipCrypto Store` | ✅ | `zip_defaults_to_zipcrypto_via_stdin` |
| 8 | ZIP AES-256 | `-mem=AES256` | ✅ `Method = AES-256 …` | ✅ | `zip_aes256_with_mem_switch` |
| 9 | Encrypted ZIP created with the password on stdin | never tested | ✅ | ✅ | same |
| 10 | Test a ZIP with the password on stdin | yes | ✅ exit 0 / wrong: exit 2, `Wrong password : <entry>` | ✅ | `zip_test_reads_password_from_stdin` |
| 11 | **Non-ASCII ZIP password** | never tested | ⚠️ **refused**: exit 2, `E_INVALIDARG`, ZipCrypto and AES alike (`café`, `⚡`, `日本`). 7z accepts any Unicode | ✅ | `zip_rejects_non_ascii_passwords` |
| 12 | `-mhe=on` on ZIP | — | ✅ refused, exit 2, `E_INVALIDARG` | ✅ | `hide_names_switch_is_rejected_for_zip` |
| 13 | Damaged hidden-names 7z, right password | — | ⚠️ damage inside the encrypted header reads exactly like a wrong password; damage to the header descriptor gives `Cannot open the file as [7z] archive` + `Headers Error` | ✅ | `hidden_names_damage_*` |
| 14 | Unreadable input | — | ✅ truncated: `Cannot open the file as [7z] archive`; not an archive: `Cannot open the file as archive`; exit 2, never "Wrong password" | ✅ | `unreadable_inputs_are_distinguishable_from_password_errors` |
| 15 | Extract a selection | never tested | ✅ names are anchored at the root; a directory brings its subtree; `-spd` makes `*?[]` literal; `@list` + `-scsUTF-8` for long selections | ✅ | `engine_extract::selection_*` |
| 16 | Progress | never tested | ✅ `-bsp1` writes `NN% <n> - <entry>` to stdout, redrawn with backspaces, a few updates per second; `-bso0 -bse2` keep stdout for progress only | ✅ same format | `progress_is_reported_on_stdout_with_bsp1` |
| 17 | Cancellation | never tested | ✅ SIGTERM: exit 255 (`Break signaled`) within ~20 ms; SIGKILL: killed. ⚠️ **partial files stay on disk** in both cases | ✅ same, 13 ms | `cancel_with_*` |
| 18 | Duplicate path inside one archive | — | ⚠️ triggers the overwrite question even in an empty folder; stdin closed → exit 255. `-aou` keeps both (`name_1`) | ✅ | `duplicate_entry_prompts_and_closed_stdin_aborts` |
| 19 | Accented names, 7z/ZIP/TAR round trip | never tested | ✅ byte for byte; NFC and NFD each preserved | ✅ | `engine_names::accented_names_round_trip_byte_for_byte` |
| 20 | ZIP with UTF-8 names, flag set or not (macOS Archive Utility style) | — | ✅ exact | ✅ | `zip_with_utf8_*` |
| 21 | **Legacy ZIP (CP437/CP850, no UTF-8 flag)** | never tested | ⚠️ no conversion: the raw OEM bytes are listed and written as the file name (invalid UTF-8); `-mcp=850/437` changes nothing | ⚠️ no conversion either, but each byte ≥ 0x80 becomes **U+EF00 + byte** (private use area): valid UTF-8 but unreadable (`été café.txt` → `\u{ef82}t\u{ef82} caf\u{ef82}.txt`), extracted silently under that name, exit 0. Reversible, and the listed name selects the entry | `zip_with_legacy_code_page_names`, `zip_legacy_entry_can_be_selected_by_its_listed_name`, `zip_code_page_switch_changes_nothing` |
| 22 | No locale at all (app launched from the Finder) | — | ✅ 7zz falls back to `locale=C.UTF-8`, names unchanged | ✅ falls back to `locale=en_US.UTF-8`, names unchanged | `missing_locale_does_not_change_utf8_names` |
| 23 | Direct `.tar.gz` / `.tar.bz2` / `.tar.xz` | never tested | ⚠️ shows one inner `x.tar`. gzip stores its name, bzip2 and xz have **no `Path` line** (derive it from the archive name); bzip2 has an empty `Size` | ✅ | `engine_tar::direct_listing_shows_only_the_inner_tar` |
| 24 | Nested type chain (`-ttar.gzip` …) | — | ⚠️ `E_NOTIMPL` for every stream codec | ✅ | `nested_type_chain_is_not_implemented` |
| 25 | Pipeline `7zz x -so A \| 7zz l/x -si -ttar` | — | ✅ lists, extracts all, extracts a selection. ⚠️ on damage only the decompressing side fails (exit 2): check both exit codes | ✅ | `pipeline_*` |
| 26 | Hostile archive: does the listing show the danger? | never tested | ✅ TAR: `../`, absolute paths, `Symbolic Link`, `Hard Link` targets. ⚠️ ZIP and 7z: paths yes, but a symlink is only visible as `l` in `Attributes`; its target is the entry data (read it with `x -so`) | ✅ | `engine_hostile::*_listing_*` |
| 27 | Hostile archive: anything written outside? | never tested | ✅ **nothing**, for TAR, ZIP, 7z and `.tar.gz` via the pipeline (see below) | ✅ nothing (absolute paths re-rooted as `dest/private/var/folders/…`) | `hostile_*_writes_nothing_outside` |
| 28 | `-snld20` | — | ⚠️ recreates the dangerous links: never use on an archive that was not checked first (see row 29) | ✅ | `snld20_recreates_dangerous_links` |
| 29 | A link whose target has `..` but stays inside (`docs/sub/l -> ../s2.txt`) | — | ⚠️ refused like a dangerous one (`Dangerous link path was ignored : <entry> : <target>`, exit 2), TAR and ZIP alike; kept with `-snld20` | ✅ | `any_parent_component_in_a_link_is_refused_even_inside_the_archive` |

### What 7zz does with hostile entries (default switches + `-aou`)

| Entry | Result | Exit |
|---|---|---|
| `../../x` | written as `dest/x` | 0 for that entry |
| `/abs/path/x` | re-rooted: `dest/abs/path/x` | 0 |
| symlink `l -> ../..` (TAR, ZIP, 7z) | replaced by an empty regular file, `Dangerous link path was ignored` | 2 |
| `l/x` written through that link | fails: `Not a directory` | 2 |
| symlink to an absolute path | kept, but re-rooted inside dest (`dest/abs/path`): harmless, yet it embeds the extraction path and would dangle after a move | 0 |
| file over a symlink of the same name | renamed `name_1` by `-aou`, nothing written through the link | 0 |
| hard link to `../..` or to an absolute path | refused (`Dangerous link path was ignored` / `Cannot create hard link`) | 2 |
| `..\..\x` in ZIP | literal file name `..\..\x` on Unix | 0 |

7zz is a solid second line of defence, but not the policy. Furozip refuses
these archives itself, before extracting (see below).

## Decisions for step 2

**Switches**

| Operation | Command line | stdin |
|---|---|---|
| List | `l -slt <archive>` | password line or nothing, then closed |
| Test | `t -bso0 -bse2 -bsp1 <archive>` | same |
| Extract | `x -bso1 -bse2 -bsp1 -aou -spd [-snld20] -o<staging> [-scsUTF-8 -x@<excludes>] <archive> [@<includes>]` (step 5) | same |
| Read one entry | `x -so -spd <archive> <name> -x!<name>/` | same |
| Create 7z | `a -bso0 -bse2 -bsp1 -t7z -p -mhe=on <archive> …` | password line, then closed |
| Create ZIP | `a … -tzip -p -mem=AES256 …` | same (ASCII password only) |
| `.tar.gz/.bz2/.xz` | `x -so <archive>` piped into `l -slt -si -ttar` or `x … -si -ttar` | — |

Never: `-p` on read operations, `-y`, a password in argv. `-snld20` only under the
conditions of step 5 below.

**Consequences**

- **Locked or failed.** Exit 255 with `Enter password` on a listing → `locked`. Exit 2 with
  `Wrong password?` → back to `locked` with « Mot de passe incorrect ou archive abîmée »
  (row 13 shows the ambiguity is real). `Cannot open the file as … archive` → `failed`.
- **Encrypted content with a visible list.** The listing succeeds with stdin closed and
  `Encrypted = +`. The password is asked at the first extraction.
- **Weak encryption.** `Method` starting with `ZipCrypto` → « Chiffrement faible ».
- **ZIP passwords.** Limited to printable ASCII in the creation form, with the reason;
  7z remains the recommended choice.
- **Cancellation.** Always runs into a staging directory that Furozip deletes after
  `wait()`. 7zz never cleans up.
- **Safety, pre-check (listing).** Refuse any entry whose path has a `..` component or is
  absolute, any TAR symlink or hard link whose target is absolute or leaves the archive
  root once resolved, and any ZIP/7z link (`Attributes` with `l`) whose target, read with
  `x -so`, does the same.
- **Safety, post-check (staging).** Before moving anything, walk the staging directory:
  no symlink may resolve outside it, no hard link may point outside it.
- **Selection.** Paths are passed as listed (escaped legacy bytes included), with `-spd`.
  A file whose name is also a directory prefix needs `-x!name/`.
- **Legacy names.** A name containing U+EF80–U+EFFF on macOS (invalid UTF-8 on Linux) is a
  legacy code-page name: shown decoded, renamed in staging after extraction.
- **Compressed tarballs.** Each operation decompresses the whole stream again. Listing a
  large `.tar.gz` costs a full read; the size to reserve is unknown for bzip2
  (and only modulo 4 GiB for gzip). The pipeline is tried only when the single stream
  entry ends in `.tar`. `-si -ttar` accepts **any** byte stream as an empty tar (exit 0,
  no entries): an empty result means "not a tar", and Furozip then shows the single
  compressed file (`core_archive::compressed_tarballs_are_traversed`). When the
  decompressing side fails, its error wins (truncated `.tar.gz` → unreadable).

## Decisions for step 5 (extraction)

- **`-bso1`, not `-bso0`.** With stdout off, a missing password is not reported as
  `Enter password` (exit 255 with only `Break signaled`). The standard output of `x` is
  short (banner, `Everything is Ok`), so keeping it costs nothing.
- **`-snld20`, conditionally.** 7zz refuses every link target containing `..`, even one
  that stays inside the archive (row 29). Furozip passes `-snld20` only when every link
  target is known from the listing, so that the pre-check has already refused the
  dangerous ones; the post-check walks the staging directory again before any move.
  Otherwise (ZIP or 7z links whose target is not listed) 7zz keeps its own refusal,
  reported as « unsafe entries ».
- **Selections.** `-scsUTF-8`, an include list `@list` of the selected entries, and an
  exclude list `-x@list` with `<file>/` for each selected file, so that a directory of the
  same name is not pulled in. Implicit directories (no entry of their own) can be
  selected. The selection is written relative to the folder shown: Furozip moves
  `staging/<shown folder>` instead of the staging root.
- **Legacy names under a selection on Linux.** The list file holds the listed name; with
  raw invalid UTF-8 bytes (Linux) 7zz answers `Incorrect item in listfile` (exit 7).
  macOS escapes those bytes as U+EF80–U+EFFF, valid UTF-8, so this only affects Linux.
- **Staging.** `.furozip-XXXXXX` in the destination (same volume, so the final move is a
  rename). Its path is recorded in a journal in the app data folder; the next start
  deletes what a crash left behind. The free space (`statvfs`) is compared with the size
  announced by the listing before anything starts.
- **After 7zz.** Legacy names decoded, permissions normalised (directories at least
  `0700`, no setuid/setgid/sticky), staging walked, `com.apple.quarantine` copied from the
  archive to every file and directory, then a merge into the destination that asks about
  each conflict (Replace, Keep Both as `name 2.ext`, Skip; a folder is never replaced by a
  file).

## Decisions for step 6 (passwords)

- **Hidden names.** `l -slt` with the password on stdin. A refusal leaves the archive
  locked; the user tries again without reopening it.
- **Visible names, encrypted content.** The password is asked at the first extraction or
  opening that reads encrypted data, before the folder panel, and checked with
  `t -bso1 -bse2 -bsp0 -spd -scsUTF-8 -x@<file>/ <archive> @<file>` on the smallest
  encrypted file that has data. `t` decompresses and checks the CRC: a wrong ZipCrypto
  password, which passes the one-byte header check once in 256, is still caught
  (`content_passwords_are_checked_before_use`). Plain entries of a partly encrypted
  archive extract without a password.
- **Where it lives.** In the Rust session, as an `Arc<Password>` shared with a running job;
  wiped (`SecretString`) when another archive replaces it and at quit. Never written to a
  file, a log or argv.
- **What remains.** The web view holds the typed text in its `<input>` until it is sent;
  the field is emptied at once, and React state never holds it. A JavaScript string cannot
  be wiped, and the IPC goes through serialised buffers on both sides: those copies last
  until the garbage collector and the allocator reuse the memory. This is the limit of a
  web view, and the reason the password is sent once per session and not per operation.

## Decisions for step 6 bis (inspector and previews)

- **Details.** The listing already holds everything the inspector shows: `Method`, `CRC`
  (eight hex digits; TAR stores none) and the Unix mode from `Attributes` or `Mode`
  (`s`/`S`/`t`/`T` included). The tree keeps them per node; method names are interned, so
  100 000 entries share a handful of strings.
- **Previews in memory.** `x -so -bsp0 -bse2 -spd -scsUTF-8 -x@<file>/ <archive> @<file>`
  (or `-si -ttar` after the decompressor for `.tar.gz` and its kin). Nothing is written to
  disk: Rust reads stdout, and the web view receives the bytes as an `ArrayBuffer`
  (`tauri::ipc::Response`), shown through a `blob:` URL (the only CSP addition).
- **Limits.** Text is cut at 256 KiB: Rust stops reading and kills 7zz once it has enough.
  Images are announced up to 32 MiB; one that turns out larger is refused. A newer
  preview cancels the previous one.
- **A hang found and fixed.** The `Command` used to start 7zz kept its own copy of the
  pipe between the decompressor and 7zz. When 7zz was stopped early, the decompressor
  never saw the pipe close and waited forever. The `Command` is now dropped right after
  `spawn`, so the only open end is the child's.

## Decisions for step 7 (creation)

- **Switches.** Every creation runs `a -bso0 -bse2 -snl -ssp -spd -scsUTF-8`: links are
  stored as links (`-snl`), the sources' access times are left alone (`-ssp`), names are
  literal (`-spd`, so `a*b?.txt` is a file, not a pattern) and the list file is UTF-8.
  Sources are given as absolute paths in a list file; 7zz stores each under its last
  component. ZIP adds `-mcu=on` (UTF-8 names flagged, read right by Windows and macOS).
- **Exclusions.** `-xr!.DS_Store -xr!__MACOSX` by default, at any depth. AppleDouble
  files (`._name`, written by macOS on FAT, exFAT and SMB disks) cannot be matched with
  `-xr!._*`: `-spd` makes the pattern literal. The sources are walked first (links not
  followed) and the `._name` files found are listed by name in a list file passed as
  `-xr@<list>`.
- **Encryption.** ZIP: `-p -mem=AES256` (never ZipCrypto); 7z: `-p` and `-mhe=on` when names
  are hidden. The password goes through stdin like everywhere else. TAR refuses one.
- **Tarballs.** A pipeline of two 7zz: `a -ttar -so -an @list` writes the tar to stdout,
  `a -t{gzip,bzip2,xz} -si<name>.tar <out>` compresses it. The progress shown is the
  producer's, from `-bsp2` on its stderr. Multithreaded xz reads about 64 MB at once, so
  for `.tar.xz` the bar moves in coarse steps while compression goes on.
- **Never over a file.** The archive is written in a staging folder next to the
  destination (same volume, journaled for crash clean-up), then given its name with
  `link(2)`, which fails rather than replace: « Photos 2.zip », « Photos 3.zip »… The
  staging folder itself is excluded, so an archive saved inside its own source does not
  contain itself.
- **Warnings are failures.** A source that vanished or cannot be read makes 7zz exit 1
  with an incomplete archive. Furozip names those files (`<path> : errno=N : …` lines,
  shown by name only) and keeps nothing.
- **Empty archives.** ZIP, 7z and TAR can be created with no source: 7zz writes a valid
  empty archive (22, 32 and 1024 bytes) from an empty list file. A compressed tarball
  cannot: nothing could ever be added to it.

## Decisions for step 8 (adding)

- **Which archives.** ZIP, 7z and TAR, opened directly (not a tarball traversed through a
  pipe): 7zz rewrites the others whole or cannot write them at all.
- **Into a folder.** 7zz adds each source at the root under its last component. Building
  the target path out of symlinks does not work: with `-snl`, 7zz fails on a symlinked
  intermediate folder (errno 22). So the items are added at the root, run from their own parent folder (`cwd`), then moved with `rn`,
  which renames a whole prefix component by component (`a` leaves `ab` alone) in all
  three formats and keeps links. Old and new names come in pairs from a list file
  (`rn -spd @pairs`), so names starting with a dash or holding `*` are safe.
- **Root collisions.** A root item named like an incoming one steps aside first
  (`rn` to `.furozip-aside-<pid>-<n>`) and comes back in the same final `rn` that moves
  the new items: each item is renamed once by the first matching pair, never chained.
- **Conflicts.** Asked item by item, as in the Finder: Replace (a folder too, whole,
  with `d`, which deletes a folder and everything below, listed or implied), Keep both
  (`name 2`, `name 3`… as when extracting) or Skip. Closing the dialog cancels all.
- **Never half updated.** The archive is copied into a staging folder next to it (a
  clone on APFS), only the copy is changed (`d`, `rn`, `a`, `rn`), and it then replaces
  the archive with `rename(2)`. A failure or a cancellation leaves the archive as it was.
- **Encryption.** When the archive has encrypted entries, the password is needed and the
  new items are encrypted with it: ZIP `-mem=AES256`, 7z `-mhe=on` when names are hidden.
  A 7z whose names are hidden asks for the password twice (to read it, then to rewrite
  it), so the stdin line is written twice; a run that asks once ignores the second line.
- **Same switches as creation.** `-snl -ssp -spd -scsUTF-8`, `-mcu=on` for ZIP, and the
  same Finder-file exclusions.

## Decisions for step 9 (editing)

- **One way to change an archive.** Adding, deleting, renaming, moving and creating a
  folder all go through `rewrite.rs`: copy next to the archive, run 7zz on the copy, read
  it again and check that what had to go is gone and what had to come is there, then
  `rename(2)`. An exit code 0 is not proof: see the next point.
- **`./` paths.** `d docs` on a TAR made with `tar -cf x.tar .` answers « Everything is Ok »
  and deletes nothing: the stored path is `./docs`. Such paths are renamed first
  (`rn ./docs docs`), and absolute ones too.
- **TARs made on a Mac.** macOS puts a binary attribute (`com.apple.provenance`) on nearly
  every file, and its `tar` stores it twice in the PAX header: `LIBARCHIVE.xattr.…` in
  base64 and `SCHILY.xattr.…` raw. A zero byte in the raw one makes 7zz drop the whole
  header: `l` prints « WARNINGS: Headers Error » **with exit 0**, and `d`, `rn` and `a`
  answer `E_NOTIMPL`. `tar_headers.rs` leaves the raw records out of the copy. An archive
  where that would lose something (no base64 twin, or a PAX `path` that differs from the
  plain name) is not updatable. ⚠️ When 7zz renames an entry, it drops its other PAX
  attributes: with `./` paths, that is every entry.
- **List files.** 7zz trims each line and drops surrounding quotes: a name that starts or
  ends with a space, a tab or a quote is written between quotes. A list file must be
  UTF-8 (exit 7 otherwise): raw legacy names (Linux) are passed as arguments after `--`.
- **Moving and renaming** are the same `rn` pairs as adding: nothing is decompressed, no
  password is needed when names are visible. **Deleting** from a 7z may repack a solid
  block, so an encrypted one needs its password; ZIP and TAR do not.
- **New folder**: an empty folder added, then `rn` into place. A folder known only by
  what it holds is written as an entry of its own when it is emptied, or it would vanish.
- **Attributes.** The copy keeps the archive's permissions, extended attributes and
  quarantine: 7zz writes a new file and loses them.
- **macOS companions.** `._name` and `__MACOSX/…/._name` follow the file they describe.
- **Changed underneath.** Size and modification time are noted when an archive is read, and
  compared before every use and again just before `rename(2)`: Furozip never writes over a
  change made by something else, it reads the archive again.

## Open points and alternatives

| Point | Status | Plan |
|---|---|---|
| Legacy code-page ZIP names | ✅ workable, implemented at step 2 | The parser maps U+EF80–U+EFFF back to the original bytes (macOS; raw bytes on Linux) and decodes them with CP437 for display (the code page 7-Zip for Windows assumes; CP850 differs only on rare characters). The listed name is kept for every 7zz call. After extraction, those entries are renamed in the staging directory before the move. |
| Behaviour without locale on macOS | ✅ harmless | 7zz defaults to `en_US.UTF-8`. Furozip still sets `LC_ALL=en_US.UTF-8` explicitly, so the behaviour does not depend on that default. |
| `.tar.gz` traversal | nested types unsupported | Pipeline (chosen). Alternative if pipelines prove fragile: decompress once into the private temp folder, at the cost of disk space. |
| Non-ASCII ZIP passwords | refused by 7zz | ASCII-only ZIP passwords in the UI. No workaround with 7zz alone. |
| Damaged vs wrong password (hidden names) | ambiguous by design | Single message, as specified. |
