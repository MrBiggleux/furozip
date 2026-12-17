# Furozip

A desktop archive explorer for macOS, in the spirit of 7-Zip. The name comes
from the *furoshiki*, the Japanese wrapping cloth.

> Work in progress. Step 1 of the plan: validating the 7-Zip engine before any UI.

## Principles

- React displays, Rust decides, `7zz` works. The web view never touches the disk.
- Every archive is hostile until proven otherwise.
- Passwords travel to `7zz` through stdin only and are wiped from memory on close.

## Development

Requirements: Rust (stable), an Apple Silicon Mac running macOS 14 or later.
Linux x86-64 works for the engine tests.

```bash
scripts/fetch-7zz.sh                 # pinned 7zz, verified against sidecar/7zz.toml
cargo test -p furozip-core           # engine validation suite
```

- `docs/engine.md`: how 7zz actually behaves, and the decisions derived from it
- `TESTING.md`: manual checks

## Licenses

Furozip is MIT licensed. It embeds 7-Zip (`7zz`), © Igor Pavlov, under the
GNU LGPL with the unRAR restriction and BSD parts: see
`THIRD_PARTY_LICENSES/7-Zip/License.txt`.
