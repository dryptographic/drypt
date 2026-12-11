# drypt · product specification

_Status: agreed 2026-12-11. Supersedes the roadmap assumptions in `TODO.md`._

drypt is a post-quantum monetary substrate: shielded notes on an append-only
commitment ledger, a native unit, a fungible asset registry, an ownerless AMM,
a stable unit, and a portal + desktop shell that make it usable.

The three names are one thing: **dryptography** is the discipline, **drypto
currency** is the money, **d** is the mark.

## Decisions

| Fork | Decision |
| --- | --- |
| Foundation | Evolve this workspace. The crates, portal and desktop are the product base. |
| First milestone | Desktop + portal: the same surface in the browser and the Tauri shell. |
| Custody | Self-custody. A phrase derives the keys; they never leave the device. |
| Asset model | Native coin plus a fungible token registry. |

## Actors

- **Holder** - owns notes, moves funds, trades. Never needs a server account.
- **Issuer** - registers a fungible asset and mints it.
- **Trader / LP** - swaps and provides liquidity to the AMM.
- **Node operator** - runs `drypt serve`; sees commitments and nullifiers, never owners.
- **Auditor** - reads `docs/audit-scope.md`, reproduces the build, checks the invariants.

## Asset model

A note is a commitment to `(amount, owner, rho, asset)`. The asset field is a
32-byte policy id; the native unit uses the all-zero id. It is bound into the
commitment and sealed inside the note, so an asset's identity is as private as
its amount.

An **asset descriptor** is `(name, symbol, decimals)`. Its id is the
domain-separated BLAKE3 hash of the length-prefixed descriptor, so any client
can recompute it and no registry operator can rename an asset under the same
id.

The **registry** is an ordered map from asset id to `(descriptor, minted)`. The
native asset is always present. Registration is idempotent-by-rejection:
re-registering an existing id fails. Minting accumulates `minted` with checked
arithmetic; a failure leaves the registry unchanged.

v1 issuance runs through the devnet's bearer-gated `/asset` sandbox: it seals a
real note to the recipient address and submits its commitment to the node. It
is a faucet, not a consensus rule. Consensus-enforced issuer signatures and
circulating-supply accounting are the next protocol gate; the UI labels the
number **minted**, never supply.

## Trust model

- Keys: phrase -> view/spend KEM seeds, expanded under `drypt/wallet/seed/v0`.
  Secrets are zeroized; `Debug` is redacted.
- Node: untrusted for privacy. It indexes commitments and nullifiers and can
  answer wrongly, but it cannot open a note or derive an owner.
- Transport: HTTP to a local node, or the in-page wasm node. TLS is a
  deployment concern, not a protocol one.
- Devnet authority: the `/asset`, `/vault` and `/amm` sandboxes hold devnet
  state behind an optional bearer token. They are not consensus.

## Surfaces

- **Portal** (Vite + TypeScript): Wallet, Assets, Vault, Trade, Cloud.
- **Desktop** (Tauri 2): the same portal in a squared, keyboard-first window
  with OS-keychain secrets and a local sidecar node.

## Roadmap

1. Baseline, spec, git history. _This session._
2. Asset registry end to end: note field, `drypt-asset`, `/asset`, portal
   Assets screen with holdings.
3. Desktop shell: no white blank boot, devtools available, squared window.
4. Trading: pools per asset pair, quotes, slippage.
5. Network: multi-node testnet, faucet, indexer.
6. Hardening: external audit, fuzzing, reproducible builds.
7. Launch.

## Non-goals for v1

Mainnet, fiat ramps, NFTs, order books, cross-chain bridges, threshold
custody, hosted accounts.

## Design roots

Zero border radius, hairline borders, monospaced numerals, dense tables,
keyboard-first navigation, no shadows-as-decoration, one accent. Restraint is
the security aesthetic: every pixel that is not information is removed.

## Open questions

- Consensus-enforced issuance: issuer ML-DSA key in the descriptor, verified
  in a mint transaction.
- Circulating supply under shielding: needs a range proof or a public burn.
- Asset-pair AMM pools and the stable unit's collateral asset.
