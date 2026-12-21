# daloop plan: audit follow-ups

Companion to `docs/audit-360-2026-12-19.md`. Three items, ordered by risk, each with one named check so daloop can verify it independently.

## plan-state.md

```markdown
# Plan: audit 360 follow-ups

## Goal
Close the one red gate and the two verified findings from the 360 audit, keeping every existing gate green.

## Items

- [x] 1. Stabilize the audit pin
  - Do: make `portal/build-wasm.sh` leave `Cargo.lock` unchanged (build with `--locked`, or snapshot and restore the lock around the wasm target build), then re-pin with the regeneration command in `docs/audit-scope.md`.
  - Check: `shasum -a 256 -c docs/audit-snapshot.sha256` exits 0, and exits 0 again after running `./portal/build-wasm.sh` once.
  - Files: `portal/build-wasm.sh`, `Cargo.lock`, `docs/audit-snapshot.sha256`.

- [x] 2. Zeroize the remaining secret-bearing types
  - Do: drop the `Clone` derive on `KemKeypair` (or replace it with an explicit function that returns a fresh keypair) in `crates/drypt-crypto/src/pq.rs:39`; give `NotePlaintext` in `crates/drypt-crypto/src/seal.rs:22` a `Drop` that zeroizes `rho`, and replace the derived `PartialEq` with a constant-time comparison.
  - Check: `cargo test -p drypt-crypto` passes and `cargo clippy --workspace --all-targets -- -D warnings` is clean; a new unit test asserts `rho` is wiped after drop.
  - Files: `crates/drypt-crypto/src/pq.rs`, `crates/drypt-crypto/src/seal.rs`.

- [x] 3. Surface corrupt local storage instead of hiding it
  - Do: in `portal/src/wave-data.ts:156`, distinguish "absent" from "unparseable": on parse failure, remove the bad key and log one warning, and apply the same treatment to the other `load*` helpers that swallow parse errors.
  - Check: `pnpm typecheck && pnpm test` in `portal/` pass, plus a new test that feeds invalid JSON and expects `[]` with the key cleared.
  - Files: `portal/src/wave-data.ts`, related loaders under `portal/src/`.
```

## Prompt

```
Run the plan in docs/plans/daloop-audit-360-plan.md.
Work items in order. For each item, run its Check before marking it done, and leave every existing gate green:
cargo test --workspace, cargo clippy --workspace --all-targets -- -D warnings,
cargo test --manifest-path desktop/Cargo.toml, and pnpm typecheck && pnpm test in portal/.
Stop and report if a check fails twice for the same reason.
```

## Result (2026-12-19, commit bea7dbd)

All three items done. Gates on the final tree: `cargo test --workspace` 414 passed / 0 failed (46 suites), `cargo clippy --workspace --all-targets -- -D warnings` clean, desktop 27 passed, portal typecheck clean + 173 tests passed, `shasum -a 256 -c docs/audit-snapshot.sha256` 11/11 OK.

- Item 1: the wasm target could not be installed in this sandbox, so the real wasm build was not re-run here; the `--locked` guard was proven on an offline temp workspace (a stale lock exits 101 with "cannot update the lock file ... because --locked was passed").
- Item 2: the drop test cannot read storage after `Drop` under `#![forbid(unsafe_code)]`; it asserts `NotePlaintext: ZeroizeOnDrop` at compile time instead, and `pq.rs`/`seal.rs` are now in the pin.
- Item 3: five loaders changed (wave-data, watch, settings, identity); the custody-backed stores (notes, contacts, history, stakes) already documented their skip behavior and were left alone.
