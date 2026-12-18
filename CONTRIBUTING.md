# Contributing

## Before you start

Read `docs/dryptographi-manifest.md` and `AGENT.md`. `TODO.md` is the
human-facing work list; `HANDOFF.md` is the loop ledger. For anything that
changes consensus, cryptography, or an invariant, open an RFC first
(`GOVERNANCE.md`).

## Build and test

    cargo test --workspace
    cargo clippy --workspace --all-targets -- -D warnings

    pnpm install
    pnpm -C portal test
    pnpm -C portal typecheck
    pnpm -C portal build

If pnpm cannot read its global config in a sandbox:

    HOME=$PWD/.pnpm-home pnpm -C portal typecheck

## What a change needs

- A focused diff: one concern per commit.
- Tests that fail without the change, for anything in `crates/` or
  `portal/tests/`.
- No new dependency without a justification in the commit message; the
  project's whole point is a small, auditable surface.
- No cryptographic primitive invented in a screen or a helper: use
  `drypt-crypto`.
- Constant-time care where secrets are compared; no secret in `Debug` output,
  logs, or error strings.
- The wire contract changes with a fixture update
  (`crates/drypt-rpc/tests/fixtures/wire.json`), never by hand-editing both
  sides.

## Style

- Rust: clippy at `-D warnings`. The tree is not rustfmt-normalized, so do
  not reformat a file you touch: match the surrounding code by hand and keep
  the diff reviewable (a workspace-wide `cargo fmt` is a separate change).
  The workspace deliberately spells out `a.mul(b)` instead of overloading
  operators in field code.
- TypeScript: strict types, no `any`, no unused imports. The portal tests use
  the built-in Node runner.
- Comments explain *why*, never *what*. A comment that restates the code is
  deleted.

## Commits and sign-off

Write imperative commit subjects (`ledger: reject a spent nullifier`). This
project uses the Developer Certificate of Origin: sign off with `git commit
-s` to certify you have the right to contribute the change under MIT.

## License

Contributions are licensed under MIT (`LICENSE`). There is no CLA.
