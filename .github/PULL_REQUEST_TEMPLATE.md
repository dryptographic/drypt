## What changed

## Why

## Checks

- [ ] `cargo test --workspace`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `pnpm -C portal test && pnpm -C portal typecheck && pnpm -C portal build`
- [ ] `cargo test --manifest-path desktop/Cargo.toml` (if the shell changed)
- [ ] No new dependency without a justification above
- [ ] Consensus, cryptography or invariant change: an RFC is open (GOVERNANCE.md)
