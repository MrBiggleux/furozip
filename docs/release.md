# Releasing Furozip

A release is a signed and notarized disk image for Macs with Apple silicon
(macOS 14 or later). `.github/workflows/release.yml` builds it on GitHub when a
`v*` tag is pushed, and nowhere else: there is no CI during development.

## What the workflow does

1. Checks that every secret below is set, and that the tag matches the version
   in `Cargo.toml` and `package.json` (`v0.1.0`, or `v0.1.0-<anything>` for a
   pre-release).
2. Asks Apple's notary service to list past submissions with the API key, so
   a wrong key fails in seconds rather than after the build.
3. Fetches the pinned `7zz` with `scripts/fetch-7zz.sh`, which checks its SHA-256
   against `sidecar/7zz.toml`.
4. Runs the tests: `npm run typecheck`, `npm test`, `cargo test --workspace --locked`.
5. `npx tauri build`: Tauri imports the certificate into a temporary keychain,
   signs `Contents/MacOS/7zz` then the app with the hardened runtime
   (`bundle.macOS.hardenedRuntime`), sends the app to Apple's notary service,
   staples the ticket to it, then builds and signs the disk image.
6. Notarizes and staples the disk image itself, which Tauri does not do.
7. Verifies, and fails the release if any check fails: strict `codesign`
   verification of the app; the runtime flag, a secure timestamp and the same
   team on `furozip` and `7zz`; stapled tickets on the app and the disk image;
   `spctl` accepts both; the re-signed `7zz` still runs.
8. Drafts a GitHub release with the disk image and `SHA256SUMS.txt`. Nothing is
   public until someone presses « Publish release ».

No entitlements are needed: Furozip loads no plug-ins, its web content runs in
WebKit's own system processes, and `7zz` is a signed child process from its own
bundle.

## Secrets

Set once, in the repository: Settings › Secrets and variables › Actions, or with
`gh secret set` from the repository folder. They never go in the repository, and
the files exported below are deleted once the secrets are set.

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | the « Developer ID Application » certificate and its private key, as a `.p12` in base64 |
| `APPLE_CERTIFICATE_PASSWORD` | the password chosen when exporting the `.p12` |
| `APPLE_SIGNING_IDENTITY` | the certificate's name, `Developer ID Application: <name> (<team id>)` |
| `APPLE_API_KEY` | the App Store Connect API key ID (10 characters) |
| `APPLE_API_ISSUER` | the issuer ID shown above the list of keys (a UUID) |
| `APPLE_API_KEY_P8` | the contents of `AuthKey_<key id>.p8` |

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
   `TESTING.md`. Then publish the draft, or tag the same commit `v0.2.0` for the
   final release.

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

- The disk image window opens without the arranged icons and background: Tauri
  cannot run Finder's layout script on a CI machine. Dragging the app to
  Applications works the same.
- Apple silicon only. An Intel build would need a second `7zz` entry in
  `sidecar/7zz.toml` and a second job.
