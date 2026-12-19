## What and why

## How it was checked

- [ ] `npm run typecheck && npm test`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`
- [ ] Bindings in `src/ipc/bindings` committed, if Rust types changed
- [ ] Tried in the app (on a Mac, or with the CI's disk image)
