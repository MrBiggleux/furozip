# The repository on GitHub

Settings that live on GitHub rather than in the repository, and the checklist
for making it public. Furozip needs a public repository: installed copies read
`latest.json` from its releases without any token, and every runner the
workflows use (macOS, Linux x86-64 and ARM64) is free for public repositories,
where a private one spends its monthly minutes, macOS ones ten times as fast.

## Before making it public

Checked on 2026-12-20, on every branch and tag:

- [x] The history holds no secret: no certificate, key or `.env` was ever
      committed (file names and contents searched for private keys, tokens and
      passwords); the Apple and updater keys live in GitHub secrets only.
- [x] Commits are authored with `noreply` addresses only (yours,
      `users.noreply.github.com`, Claude's and GitHub's): no personal e-mail is
      exposed.
- [x] The logs of past Actions runs become public too: in the two release runs
      (`v0.1.0-rc.1`, `v0.1.0`) every secret is masked (`***`); what remains
      in clear is notarization submission ids and runner paths.
- [x] No personal path or host name in the files (`/Users/Shared` only), no large
      binary in the history (the biggest blob is the 200 KB icon).
- [x] The branch `claude/ecstatic-brahmagupta-m8a56y` was squash-merged into
      `main` by pull request 1 (same tree): it can be deleted, nothing in it is
      new.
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

Runs refused while the repository was private (« recent account payments have
failed or your spending limit needs to be increased ») do not restart by
themselves: open the run in the Actions tab › « Re-run all jobs », or push to
the branch.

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
