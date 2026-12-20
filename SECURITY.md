# Security

Furozip opens archives that come from anywhere, so it treats every archive as
hostile (README, « Principles »). If you find a way around that, thank you for
telling us privately first.

## Reporting a vulnerability

Use GitHub's private reporting: the repository's **Security** tab ›
**Report a vulnerability**. Please do not open a public issue.

Useful to include: the Furozip version, the system (macOS version or Linux distribution), what the archive does (a
sample if you can share one, or how to build it), and what happens.

You will get an answer within a week. Fixes ship as a new release, which
installed copies (0.2 and later) offer to install by themselves.

## In scope

- An archive that writes outside the folder chosen for extraction, or follows a
  link out of it.
- A password that ends up on disk, in a log, or on a command line.
- The web view reaching the disk, the network or a command it was not given
  (`src-tauri/capabilities/main.json`).
- An update that installs without a valid signature (`src-tauri/src/update.rs`).

## Supported versions

Only the latest release.
