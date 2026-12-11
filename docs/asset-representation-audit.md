# Asset representation audit

_2026-12-11, loop session 15. Scope: `drypt-note`, `drypt-ledger`, `drypt-rpc`,
`drypt-wasm`, the portal, and the `/asset` sandbox in `drypt-cli`._

The question: does a 32-byte asset id mean the same thing everywhere it travels,
and can any surface lose, truncate, mis-scale or resurrect a value?

## Representation

| Surface | Shape | Evidence |
| --- | --- | --- |
| Identity | `AssetId = [u8; 32]`; the native unit is all zero | `drypt-asset/src/lib.rs:19-22` |
| Derived id | BLAKE3 over a domain string and a length-prefixed descriptor | `drypt-asset/src/lib.rs:115-128` |
| Note | a field of `Note`, bound into the commitment | `drypt-note/src/lib.rs:90-97` |
| Sealed payload | `amount ‖ rho ‖ asset`, 72 bytes, authenticated | `drypt-crypto/src/seal.rs:19,127-132` |
| Ledger | asset-agnostic: a commitment is an opaque 32-byte node | `drypt-ledger/src/lib.rs` (no asset mention) |
| Wasm | lowercase hex, 32 bytes, validated by `node()` | `drypt-wasm/src/lib.rs:88,127` |
| Portal | `NATIVE = "00".repeat(32)`; strict sandbox decoders | `portal/src/screens/assets.ts:8`, `portal/src/sandbox.ts:117,200` |
| Amounts | note amount `u64`; registry total `u128`; mint widens, never truncates | `drypt-asset/src/lib.rs:187-198` |

Two naming traps, neither a bug: `portal/src/json.ts:59-63` calls its
decimal-integer validator `wad`, but it does no 1e18 scaling; and the portal's
`NATIVE` constant is the same all-zero id as `NATIVE_ASSET`, not a separate
convention.

## Findings

### Fixed

- **A1 (durability, low) - read-only polls were journaled.** Every `POST` body
  to `/vault`, `/amm` and `/asset` was appended to `sandbox.jsonl` before it ran,
  including `status`, so each screen refresh grew the journal forever. Fixed
  with `record_if_mutating` (`drypt-cli/src/main.rs:667`), covered by
  `read_only_polls_are_not_journaled`.

### Open

- **A2 (value accounting, medium) - a restart can resurrect a failed mint.**
  The `/asset` dispatch journals the request before running it
  (`drypt-cli/src/main.rs:644`), boot replay applies every journaled action, and
  `mint_asset` applies the registry increment and returns immediately when
  replaying (`drypt-cli/src/main.rs:1157-1159`) - it never repeats the seal or
  the submission. If the original mint failed *after* the registry increment
  (malformed address, RNG failure, node rejecting the block), the registry is
  unchanged in the original run but the restart applies the mint anyway, so
  `minted` claims a note that does not exist. Recommended fix: journal a mint
  only after the node accepts it (the crash window then under-counts instead of
  over-counting), or journal a confirmation record and replay only confirmed
  mints.
- **A3 (gap) - no asset surface in the node contract.** `drypt-rpc` has no asset
  method (`crates/drypt-rpc/src/lib.rs:17-31`) and `portal/src/wire.ts` has no
  asset type; the Assets screen talks to the separate `/asset` sandbox. This is
  the ledger's open task "Expose assets through RPC, wasm and the portal wire
  mirror".
- **A4 (UX, minor) - the Wallet screen never shows a note's asset**, so a note
  in a non-native asset looks like native funds in the wallet list.

## Verified invariants

- The descriptor id is field-sensitive and deterministic, and never equals the
  native id (`drypt-asset` tests `descriptor_ids_are_deterministic_and_field_sensitive`).
- The native unit is always registered and sorts first (`native_is_always_present_and_first`).
- The note commitment binds `asset` alongside amount, owner and `rho`
  (`drypt-note` test `commitment_binds_every_field`).
- Wasm and portal agree on lowercase hex and on the all-zero native id; the
  portal decoders reject anything else rather than casting it.
- A `u64` note amount widens into the `u128` registry total without truncation.

## How to reproduce

```sh
export CARGO_HOME=$PWD/.cargo-home
cargo test -p drypt-cli --offline          # 14 passed, incl. the A1 regression
cargo test -p drypt-asset -p drypt-note -p drypt-crypto --offline
```
