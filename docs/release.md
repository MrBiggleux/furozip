# Releasing Furozip

A release is a signed and notarized disk image for Macs with Apple silicon
(macOS 14 or later), an AppImage, a `.deb` and an `.rpm` for Linux on x86-64
and on ARM64, and the signatures installed copies check before they update.
`.github/workflows/release.yml` builds it on GitHub when a `v*` tag is pushed,
and nowhere else. During development, `.github/workflows/ci.yml` runs the
checks on every push to `main` and every pull request, and builds the same
packages unsigned (no secret needed).

## What the workflow does

Four jobs: `prepare`, then `macos` and `linux` (x86-64 and ARM64) side by side,
then `publish`. The `macos` job:

1. Checks that every secret below is set, that the tag matches the version
   in `Cargo.toml` and `package.json` (`v0.1.0`, or `v0.1.0-<anything>` for a
   pre-release), and that `tauri.conf.json` holds a real updater public key.
2. Asks Apple's notary service to list past submissions with the API key, so
   a wrong key fails in seconds rather than after the build.
3. Fetches the pinned `7zz` with `scripts/fetch-7zz.sh`, which checks its SHA-256
   against `sidecar/7zz.toml`.
4. Runs the tests: `npm run typecheck`, `npm test`, `cargo test --workspace --locked`.
5. `npx tauri build`: Tauri imports the certificate into a temporary keychain,
   signs `Contents/MacOS/7zz` then the app with the hardened runtime
   (`bundle.macOS.hardenedRuntime`), sends the app to Apple's notary service,
   staples the ticket to it, then builds and signs the disk image. It also packs
   the stapled app as `Furozip.app.tar.gz` and signs it with the updater key.
6. Notarizes and staples the disk image itself, which Tauri does not do.
7. Verifies, and fails the release if any check fails: strict `codesign`
   verification of the app; the runtime flag, a secure timestamp and the same
   team on `furozip` and `7zz`; stapled tickets on the app and the disk image;
   `spctl` accepts both; the re-signed `7zz` still runs. The app inside the
   updater archive passes the same checks, and its signature was made by the
   key the app trusts.

The `linux` job runs on Ubuntu 22.04, the oldest supported one, so that the
packages run on any distribution with its glibc or a newer one (Debian 12,
Fedora 36, Ubuntu 22.04 and later), once on an x86-64 machine and once on an
ARM64 one:

1. Fetches the pinned `7zz` for its architecture and runs the tests.
2. `npx tauri build --bundles appimage,deb,rpm`, with the settings of
   `src-tauri/tauri.linux.conf.json`: `7zz` is installed as
   `/usr/bin/furozip-7zz` (the distributions' `7zip` package owns
   `/usr/bin/7zz`), and the `.desktop` file declares the archive types Furozip
   opens. Each package is signed with the updater key.
3. Verifies, and fails the release if any check fails: the `.deb` and `.rpm`
   hold `furozip` and `furozip-7zz` but no `7zz`; the `.desktop` file lists the
   archive types; `furozip-7zz` runs from the `.deb` and from the AppImage; the
   three signatures were made by the key the app trusts.

The `publish` job:

1. Writes `latest.json`, the updater's manifest: the version, then for each
   platform the URL of its package and its signature. A Mac looks for
   `darwin-aarch64-app`; a Linux copy looks for `linux-<arch>-appimage`,
   `-deb` or `-rpm`, according to the package it came from.
2. Drafts a GitHub release with the disk image, the updater archive, the Linux
   packages, every signature, `latest.json` and `SHA256SUMS.txt`. Nothing is
   public until someone presses « Publish release ».

No entitlements are needed: Furozip loads no plug-ins, its web content runs in
WebKit's own system processes, and `7zz` is a signed child process from its own
bundle.

## Secrets

Set once, in the repository's `release` environment: Settings › Environments ›
`release` (it appears after the first release run; create it otherwise), or
with `gh secret set --env release` from the repository folder. Under
« Deployment branches and tags », allow only the tag pattern `v*`: then no
other workflow, and no pull request, can read them. Secrets set for the whole
repository (Settings › Secrets and variables › Actions, `gh secret set`) work
too, without that protection. They never go in the repository, and the files
exported below are deleted once the secrets are set.

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | the « Developer ID Application » certificate and its private key, as a `.p12` in base64 |
| `APPLE_CERTIFICATE_PASSWORD` | the password chosen when exporting the `.p12` |
| `APPLE_SIGNING_IDENTITY` | the certificate's name, `Developer ID Application: <name> (<team id>)` |
| `APPLE_API_KEY` | the App Store Connect API key ID (10 characters) |
| `APPLE_API_ISSUER` | the issuer ID shown above the list of keys (a UUID) |
| `APPLE_API_KEY_P8` | the contents of `AuthKey_<key id>.p8` |
| `TAURI_SIGNING_PRIVATE_KEY` | the updater's private key, contents of `furozip.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | its password |

### Certificate

1. Keychain Access › login › My Certificates: unfold « Developer ID Application: … »
   to check that the private key is there, then right-click the certificate ›
   Export, format `.p12`, with a strong password.
2. In the repository folder:

   ```bash
   openssl base64 -A -in ~/Desktop/DeveloperID.p12 -out ~/Desktop/certificate-base64.txt
   ```

   ```bash
   gh secret set APPLE_CERTIFICATE < ~/Desktop/certificate-base64.txt
   ```

   ```bash
   gh secret set APPLE_CERTIFICATE_PASSWORD
   ```

   (`gh` asks for the value, so it stays out of the shell history.)
3. The exact identity name, to copy into the next secret:

   ```bash
   security find-identity -v -p codesigning
   ```

   ```bash
   gh secret set APPLE_SIGNING_IDENTITY
   ```

4. Delete `DeveloperID.p12` and `certificate-base64.txt`.

### Notarization key

1. App Store Connect › Users and Access › Integrations › Team Keys › « + »:
   name « Furozip release », access « Developer ». Download the `.p8` file: Apple
   offers it only once.
2. Note the Key ID in the list and the Issuer ID above it, then:

   ```bash
   gh secret set APPLE_API_KEY
   ```

   ```bash
   gh secret set APPLE_API_ISSUER
   ```

   ```bash
   gh secret set APPLE_API_KEY_P8 < ~/Downloads/AuthKey_XXXXXXXXXX.p8
   ```

3. Keep the `.p8` somewhere safe (a password manager) or revoke the key and make
   a new one when needed.

### Updater key

Installed copies install an update only if its signature matches the public
key built into them (`plugins.updater.pubkey` in `src-tauri/tauri.conf.json`).
This key is not Apple's: it is a minisign key made once, for Furozip only.

1. On the Mac, outside the repository:

   ```bash
   npx tauri signer generate -w ~/.tauri/furozip.key
   ```

   It asks for a password: choose a strong one, it is the second secret.
2. Copy the whole contents of `~/.tauri/furozip.key.pub` (one line of base64)
   into `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`, in place of
   `REPLACE-ME…`, and commit. The public key is meant to be public.
3. Then:

   ```bash
   gh secret set TAURI_SIGNING_PRIVATE_KEY --env release < ~/.tauri/furozip.key
   ```

   ```bash
   gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --env release
   ```

4. Keep `furozip.key` and its password in a password manager. **If it is lost,
   copies already installed can never update again**: a new key means a new
   app that everyone downloads by hand once more. If it leaks, someone could
   sign an update, but would still need to publish it here: revoke it by
   releasing a version with a new key, at once.

## Making a release

1. Set the version in `Cargo.toml` (`[workspace.package]`) and in `package.json`:

   ```bash
   npm version 0.2.0 --no-git-tag-version
   ```

   then edit `Cargo.toml` and run `cargo check` so `Cargo.lock` follows (the
   workflow builds with `--locked`). Commit.
2. Try it as a pre-release first: tag the commit and push the tag.

   ```bash
   git tag v0.2.0-rc.1 <sha>
   ```

   ```bash
   git push origin v0.2.0-rc.1
   ```

3. Follow the run in the Actions tab (20 to 40 minutes, most of it Apple's
   notary service). When it succeeds, a draft release waits under Releases.
4. Download the disk image from the draft and go through « Step 9 » of
   `TESTING.md`, then the Linux packages and « Step 14 ». Then publish the
   draft, or tag the same commit `v0.2.0` for the final release.
5. Once the final release is published, installed copies find it within a day
   (at their next launch, or Furozip › Check for Updates…). GitHub serves
   `releases/latest/download/latest.json` from the latest published release
   that is not a pre-release: drafts and release candidates are never offered.

If a run fails, read the step that failed: a missing secret, a tag that does not
match the version and a rejected notarization (its log is printed) all stop
before anything is published. Fix, then delete the tag and push it again:

```bash
git push --delete origin v0.2.0-rc.1
```

```bash
git tag -d v0.2.0-rc.1
```

## Known limits

- Furozip 0.1.0 has no updater: its users download 0.2.0 by hand once; from
  then on, updates come by themselves. The repository must be public, or
  installed copies cannot read `latest.json`.
- An app run from the disk image, or never moved out of Downloads (macOS then
  runs it from a temporary read-only copy), cannot replace itself: the update
  card says to move it to Applications.

- The disk image window opens without the arranged icons and background: Tauri
  cannot run Finder's layout script on a CI machine. Dragging the app to
  Applications works the same.
- Apple silicon only on macOS. An Intel build would need a second `7zz` entry
  in `sidecar/7zz.toml` and a second job.
- The Linux packages are not signed with GPG: their integrity comes from
  HTTPS, `SHA256SUMS.txt` and, for updates, the updater signature. There is no
  APT or DNF repository either: Furozip updates the package it was installed
  from itself.
- A Linux copy that did not come from one of these packages (built from source,
  repackaged by a distribution) does not update itself: the update card says so.
