# Furozip

A desktop archive explorer for macOS, in the spirit of 7-Zip. The name comes
from the *furoshiki*, the Japanese wrapping cloth.

> Work in progress. Step 2 of the plan: the Rust core (no UI yet).

## Principles

- React displays, Rust decides, `7zz` works. The web view never touches the disk.
- Every archive is hostile until proven otherwise.
- Passwords travel to `7zz` through stdin only and are wiped from memory on close.

## Development

Requirements: Rust (stable), an Apple Silicon Mac running macOS 14 or later.
Linux x86-64 works for the engine tests.

```bash
scripts/fetch-7zz.sh                 # pinned 7zz, verified against sidecar/7zz.toml
cargo test -p furozip-core           # engine validation + core tests
cargo test --release -p furozip-core --test core_perf -- --nocapture   # 100k-entry timings
cargo run -p furozip-core --example browse -- some.zip --find report  # browse from the terminal
```

`crates/core` holds everything that does not need a window: the 7zz runner
(`engine`), the `-slt` parser (`listing`), the in-memory tree with sort and search
(`tree`), the safety checks (`safety`), passwords (`secret`) and errors (`error`).

- `docs/engine.md`: how 7zz actually behaves, and the decisions derived from it
- `TESTING.md`: manual checks

## Licenses

Furozip is MIT licensed. It embeds 7-Zip (`7zz`), © Igor Pavlov, under the
GNU LGPL with the unRAR restriction and BSD parts: see
`THIRD_PARTY_LICENSES/7-Zip/License.txt`.
