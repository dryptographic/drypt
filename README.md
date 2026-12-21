# drypt

**Post-quantum money built from notes and hashes.** drypt is a sovereign
monetary substrate: an append-only commitment ledger, shielded notes, an
issuer-gated asset registry, a USD-denominated stable unit, an ownerless AMM,
connectors, an agent runtime, a web portal and a Tauri desktop shell: on
standardized post-quantum primitives.

[![drypt · Hydrologic: the mark as a water vessel, a seamless loop](docs/media/hydrologic-poster.jpg)](docs/media/hydrologic-loop.mp4)

_The mark as a water vessel: vapour, a glass droplet, a waterline. Click the
still for the 720p loop (24 s), or watch the [walkthrough preview](docs/media/walkthrough-preview.mp4)
of the product itself._

> **Status: devnet, unaudited.** Spend authorisation, range proofs and
> value-conservation proofs are not implemented yet, so the ledger does not
> verify that a spent nullifier belongs to a note or that value balances. Do
> not put real funds anywhere near it. `docs/dryptographi-manifest.md` states
> exactly what is claimed and which gates have not passed.

## About drypt

drypt is the product, **dryptographi** the organisation, **drypto** the currency
and **d** the mark. The three names are one thing: post-quantum money built from
notes and hashes, with no chain above it, no account table in it and no custodian
behind it.

Money on the internet today is either custodial, transparent, or secured by
assumptions a quantum computer would break. drypt takes the opposite position:
notes instead of accounts, hashes instead of pairings, keys that never leave
the device, and a node small enough to run on a laptop.

- **Post-quantum by construction**: ML-KEM-768 for note sealing, ML-DSA-65 for
  signatures, BLAKE3 for commitments, ChaCha20-Poly1305 for payloads,
  Argon2id for the vault key. Every claim names its assumption: MLWE/SIS for
  the lattice primitives, hash security for BLAKE3. No "quantum-safe" sticker.
- **Private by default**: a note is a commitment to `(amount, owner, rho,
  asset)`, sealed so only its owner can open it. The node sees commitments and
  nullifiers, never notes, and there is no user table.
- **Sovereign**: no chain above it, no rollup, no token sale, no KYC inside
  the protocol. A full node, the portal and the desktop shell run locally.
- **Honest about the gap**: a commitment without a range proof and a
  conservation proof is a promise, not money. The manifest names that
  obligation instead of hiding it.

## What exists today

| Surface | State |
| --- | --- |
| Commitment ledger (MMR, inclusion proofs, block codec) | working |
| Shielded notes: ML-KEM-768 sealing, view/spend split | working |
| Wallet: phrase-derived keys, scan, seal, spend, watch-only | working |
| Asset registry: policy-quorum mints, supply caps, marks, renunciation | working |
| Stable unit: CDP engine with exact WAD math | working (portal: stability pool only) |
| AMM: pair-and-venue constant-product pools | working |
| Staking: fee split, pro-rata reward account | working |
| Oracle: signed quotes, feeder quorum, median | working (`drypt-oracle`) |
| Governance: signed proposals, timelock, activation | library only (`drypt-governance`) |
| Node: JSON contract, durable block log, peer sync, producer seals | working |
| Portal (8 screens) and Tauri 2 desktop shell | working |
| Spend authorisation, range/conservation proofs (I1, I2) | **not implemented** |
| Non-inclusion for light clients (I3) | prototype |
| Consensus with finality | attestation quorum wired into the sequencer; devnet producer set |
| External audit | **not done** |

The full statement is `docs/dryptographi-manifest.md`; the audit brief is
`docs/audit-scope.md`.

## Quick start

Requires Rust 1.87+ (edition 2024) and, for the portal, Node 24+ with pnpm.

```sh
cargo test --workspace                  # the Rust suite
cargo run -p drypt-cli -- demo          # narrated protocol walkthrough
cargo run -p drypt-cli -- serve         # node + sandboxes on 127.0.0.1:8787
cargo run -p drypt-cli -- node start    # the node detached, no app or window
cargo run --release -p drypt-cli -- bench   # primitive sizes and timings
```

## Walkthrough: the protocol in one command

`drypt demo` prints every step with real sizes and real verifications:

```text
── 01 · identity ───────────────────────────────────────────────────
  ML-DSA-65       verifying key 1,952 B · signature 3,309 B
  verify          ok: true
  tampered        rejected: true

── 02 · wallet ─────────────────────────────────────────────────────
  ML-KEM-768      view key 1,184 B · spend key 1,184 B
  split           view reads amounts · spend authorises the note

── 03 · seal a note ────────────────────────────────────────────────
  recipient       opens 1,000 drops
  view-only       reads amount: true · owner tag: hidden
  stranger        learns nothing: true

── 05 · spend ──────────────────────────────────────────────────────
  double spend    rejected · nullifier … already spent
  tampered block  rejected · notes root … does not match …

── 08 · liquidity pool ─────────────────────────────────────────────
  swap            1 A in → 1.795677406443866319 B out · fee 0.003
  min out         rejected · output is below the caller's minimum
```

Pass a phrase (`drypt demo "your words here"`) to make the run deterministic.

## Walkthrough: a node and the wire contract

```sh
cargo run -p drypt-cli -- serve --data-dir ./node-data
```

In a second shell:

```sh
curl -s http://127.0.0.1:8787/health
curl -s http://127.0.0.1:8787/rpc -H 'Content-Type: application/json' -d '{"method":"status"}'
```

`--data-dir` makes the state durable: `<data-dir>/blocks.log` is the chain and
`<data-dir>/sandbox.jsonl` the vault, pool, asset and directory actions, both
replayed at boot. `DRYPT_SERVE_TOKEN` requires a bearer token on the POST
routes; set `VITE_DRYPT_TOKEN` when building the portal to match.

Follow another node with `--peer http://host:port` (repeatable), or join the
testnet with `--chain-id testnet --seed host:8788`. `deploy/testnet/` is the
runbook, `docs/network.md` the design.

## Walkthrough: the portal

```sh
pnpm install
scripts/dev.sh        # builds the node, serves it on :8788, Vite on :5173
```

Or point Vite at an already running node:

```sh
pnpm -C portal dev    # :5173, proxying /rpc /vault /amm /asset /directory /health
```

Eight screens: **Home, Wallet, Create, Market, Stable, Network, Settings,
Learn**, plus a coin's own page at `#/asset/<id>`. Home is the landing. Learn
is the reference beside Settings: the water cycle of the product in six
stops, each linking to the screen that does the thing, plus the first-mint
walkthrough, the laptop-node steps and moving custody between machines.
The Wallet unlocks from a recovery phrase, keeps sealed notes in custody and
spends them; Create mints a coin, publishes its mark and renounces the mint;
Market trades over real AMM pools and draws the dryp waves (droplets on a
waterline, one mark per observation; never a candle); Network is a chain
browser; Stable is the stability pool: deposit the unit, claim the collateral
seized at liquidation, withdraw. No borrowing surface is offered.

Screen-by-screen previews, captured from the real app: [`docs/walkthrough/`](docs/walkthrough/README.md).

The in-page wasm transport is optional:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
pnpm -C portal wasm
VITE_DRYPT_TRANSPORT=wasm pnpm -C portal dev
```

## Walkthrough: the desktop app

`pnpm dist` builds both release binaries and packages them for this machine:
`dist/Drypt.dmg` on macOS, `dist/drypt_<version>_<arch>.deb` on Linux.

```sh
pnpm dist                                        # DMG on macOS, .deb on Linux
sudo apt install ./dist/drypt_0.0.1_amd64.deb    # Linux install
```

The shell embeds the portal, launches the node as a sidecar with a per-launch
bearer token, keeps secrets in the OS keychain (macOS Keychain, Linux Secret
Service) and auto-locks after five idle minutes.

The shell in motion, captured from the macOS build:

| [![the vault gate: unlocking the vault](docs/media/vault-unlock-poster.jpg)](docs/media/vault-unlock.mp4) | [![the Learn reference: the water-cycle lexicon](docs/media/learn-tour-poster.jpg)](docs/media/learn-tour.mp4) |
| --- | --- |
| Unlocking the vault (22 s) | The Learn reference (35 s) |

## Staking and the payout pool

Staking is how a coin's holders share the fee its market pays. Notes are
shielded, so holders cannot be enumerated and a per-wallet dividend would be
Sybil-trivial: a holder opts in by freezing a note, and the reward account
divides by stake, never by identity. The design is
[`docs/holder-rewards.md`](docs/holder-rewards.md); the decision record is
[`docs/adr/0008-stake-fee-split.md`](docs/adr/0008-stake-fee-split.md).

### Where the fee goes

A swap pays 0.3% (`FEE_BPS = LP_FEE_BPS + REWARD_BPS`, 25 + 5 in
`crates/drypt-amm/src/lib.rs`), charged in the input asset. It splits by pool
kind:

| Pool | Liquidity providers | Stakers of the input asset |
| --- | --- | --- |
| LP pool (shares exist) | 25 bps stays in the reserve | 5 bps leaves it as `SwapNotes.reward` |
| Minted pool (no LP shares) | none to pay | all 30 bps |

The reward part leaves the reserve and is credited to that asset's reward
account. A mint pays no fee: issuance is not a trade, so the pool earns only
from swaps ([ADR 0009](docs/adr/0009-no-protocol-mint-fee.md)). Slippage is not
revenue either: it is the trader's own bound.

### The reward account

One per asset (`RewardPool` in `crates/drypt-staking/src/lib.rs`):

```text
RewardPool {
    total_staked: u128,
    reward_per_share: u128,   // WAD, monotone
    remainder: u128,          // rounding the pool keeps
}
```

A fee deposit is `reward_per_share += floor(fee * WAD / total_staked)`, and
the index can only rise. A stake settles against the index and keeps its exact
baseline, `debt + debt_frac / WAD`, so a later claim cannot round up:

```text
claim = floor(amount * index / WAD) - debt      // the fraction goes to the pool
```

Rounding always favors the pool, so the sum of claims can never exceed the
deposits. With nothing staked, a fee is parked and the first staker takes it.

### Freezing and thawing

A stake is a note locked to the staking program with a public stake id, a
commitment over the note and the height: the amount is public, the owner is
not, and the note's nullifier is recorded for good, so one note freezes once
(`crates/drypt-staking/src/custody.rs`). Two heights bound it:

- it earns from 32 blocks after it was frozen (`MIN_STAKE_AGE_BLOCKS`), so a
  stake cannot be created just before a fee and dilute the stakers who earned
  it;
- its principal thaws at 720 blocks (`UNBOND_BLOCKS`), and it keeps earning
  while it waits.

Unbonding is measured in blocks, never seconds: a block header has no
timestamp. Staking is a privacy-reducing opt-in: the amount and the index are
public, so anyone can compute the accrued reward, while the owner stays hidden.
The portal's Market screen carries the stake card, backed by the `/staking`
sandbox `drypt serve` exposes; a node follows the chain instead.

### The books

Every reward unit is in exactly one place, and the reward ledger's tests audit
this identity after every step:

```text
deposited = claimed + parked + remainder + dust / WAD
          + Σ (pending + exact entitlement)
```

## Layout

- `crates/`: the Rust workspace: crypto, note, wallet, ledger, rpc, node,
  asset, stable, amm, connectors, agent, consensus, wasm, research prototypes,
  and the `drypt` CLI.
- `portal/`: the Vite + TypeScript portal.
- `desktop/`: the Tauri 2 desktop shell (macOS DMG, Linux .deb).
- `deploy/testnet/`: the testnet runbook and systemd unit.
- `docs/`: the manifest, audit scope, ADRs, network design and research notes.

## Testing

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm -C portal test        # node's built-in runner, no test framework
pnpm -C portal typecheck
pnpm -C portal build
```

`scripts/repro-check.sh [package] [artifact]` rebuilds one artifact twice and
compares the bytes.

## Documentation

- `docs/dryptographi-manifest.md`: the constitution: claims, obligations, gates.
- `docs/audit-scope.md`: what an external audit covers, and the invariants.
- `docs/network.md`: chain id, producer seals, peer sync.
- `docs/dryp-wave.md`: the dryp mark: what a wave encodes, and what it refuses to.
- `docs/run-a-node.md`: what a node needs, laptop vs VPS, who pays for it, and
  running it headless with `drypt node`.
- `docs/walkthrough/`: the eight screens and the node panel, captured.
- `docs/launch-readiness.md`: what can ship now, what the gates still block.
- `docs/positioning.md`: what drypt is, in one sentence, and the language rules.
- `docs/claims.md`: every public claim and the evidence behind it.
- `docs/node-roles.md`: producer, seed, follower, sidecar, light client: what each verifies.
- `docs/premortem-2026-12-17.md`: the fourteen ways this fails, with tripwires.
- `docs/mirroring.md`: GitHub as authority, twigpine as backup when added.
- `docs/adr/`: the decisions behind the primitives, proofs, consensus and money.
- `docs/research-spikes.md`: open research questions with exit criteria.
- `AGENT.md`: orientation for working in the repo.

`HANDOFF.md` and `TODO.md` are the development ledger and work list, kept in
the open on purpose; they are not user documentation.

## Built with Savant

This repository is an entry for [Subquadratic's Contextmaxxing
Competition](https://subq.ai/contextmax), and essentially everything in it was
written by **Savant**, SubQ's long-context model: the Rust workspace (crypto,
note, wallet, ledger, rpc, node, asset, stable, amm, connectors, agent,
consensus, wasm and the CLI), the portal's eight screens, the Tauri desktop
shell, the test suites, the documentation and the Hydrologic loop above. The
human half was direction: the brief, the decisions, the gates, and the review
of every claim.

The long context is the method, not a detail. The tree is on the order of half
a million tokens of Rust, TypeScript and documentation, and the build ran as a
sequence of sessions, each one holding the whole workspace in context at once:
no chunking, no retrieval, no summarised code. The money path needed exactly
that. A change to the wire contract crosses `drypt-rpc`, the TypeScript mirror
in `portal/src/wire.ts`, the golden fixtures, two test suites and the wire
documentation in one move, and the model held every side of that surface in
the same context when it moved. State passed between sessions through the open
ledger (`HANDOFF.md`, `TODO.md`, `docs/plan-log.md`), which the next session
read in full: thirty-seven logged closes and counting, each a fresh model
arriving at the entire project rather than a fragment of it.

## Security

Read `SECURITY.md` before reporting anything. This is unaudited prototype
software; the manifest's gates G0-G5 are the path to a launch decision, and no
launch happens before an external audit of the whole money path.

## Contributing

`CONTRIBUTING.md`, `GOVERNANCE.md` and `CODE_OF_CONDUCT.md`. Invariant changes
need a quorum; no single maintainer can change one alone.

## License

MIT: see `LICENSE`. The name and the droplet mark are covered by
`TRADEMARK.md`.
