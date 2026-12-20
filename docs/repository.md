# The repository on GitHub

Settings that live on GitHub rather than in the repository, and the checklist
for making it public. Furozip needs a public repository: installed copies read
`latest.json` from its releases without any token, and every runner the
workflows use (macOS, Linux x86-64 and ARM64) is free for public repositories,
where a private one spends its monthly minutes, macOS ones ten times as fast.

## Before making it public

Checked on 2026-12-19:

- [x] The history holds no secret: no certificate, key or `.env` was ever
      committed; the Apple and updater keys live in GitHub secrets only.
- [x] Commits are authored with the `users.noreply.github.com` address: no
      personal e-mail is exposed.
- [x] `LICENSE` (GPL-3.0-or-later) and `THIRD_PARTY_LICENSES/7-Zip` are in
      place: 7-Zip's LGPL and unRAR terms allow redistribution of `7zz`, which
      runs as a separate program, with its licence.
- [x] `SECURITY.md`, `CONTRIBUTING.md`, issue and pull request templates.
- [x] `release.yml` runs in the `release` environment; `ci.yml` needs no secret.

## Making it public

Settings › General › Danger Zone › Change visibility › Public. Or, from the
repository folder:

```bash
gh repo edit --visibility public --accept-visibility-change-consequences
```

Stars, watchers and forks start from zero; existing releases, issues and
Actions history stay.

## Right after

1. **Description and topics** (Settings › General, or the ⚙ next to « About »):
   « Archive explorer for macOS and Linux, in the spirit of 7-Zip », topics
   `macos`, `linux`, `archive`, `7zip`, `tauri`, `react`, `rust`.
2. **Security** (Settings › Code security): turn on « Private vulnerability
   reporting » (SECURITY.md points to it), « Dependabot alerts », « Secret
   scanning » and « Push protection ».
3. **The `release` environment** (Settings › Environments › release): under
   « Deployment branches and tags », « Selected branches and tags », add the
   tag rule `v*`. Move the eight release secrets there (docs/release.md,
   « Secrets »), then delete the repository-wide copies.
4. **Actions** (Settings › Actions › General):
   - « Fork pull request workflows from outside collaborators »: « Require
     approval for first-time contributors » (the default) or stricter.
   - « Workflow permissions »: « Read repository contents and packages
     permissions ». Each workflow asks for more where it needs it.
5. **Protect `main`** (Settings › Rules › Rulesets › New branch ruleset), target
   the default branch:
   - « Restrict deletions » and « Block force pushes »;
   - « Require a pull request before merging » (0 approvals is fine alone);
   - « Require status checks to pass »: `Checks (Linux)`,
     `macOS build (Apple Silicon, unsigned)`, `Linux build (x86-64, unsigned)`
     and `Linux build (ARM64, unsigned)` (they can be picked once the CI has
     run once).
   - Add yourself to the bypass list if you want to keep pushing directly.
6. **Tags**: a second ruleset, target tags `v*`, « Restrict creations »,
   « Restrict updates », « Restrict deletions », with yourself in the bypass
   list: only you can start a release.
