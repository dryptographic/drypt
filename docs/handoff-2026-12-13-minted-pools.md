# Handoff · minted pools, finality and live dialing (2026-12-13)

## State

Everything below is implemented, tested and committed locally (`drypt` has no
remote by decision, so nothing was pushed). The full gate is green:

- `cargo test --workspace` - every binary, 0 failures
- `cargo clippy --workspace --all-targets -- -D warnings` - clean
- `pnpm -C portal test` - 99 tests, 0 failures
- `pnpm -C portal typecheck` and `pnpm -C portal build` - green
- `dist/Drypt.dmg` rebuilt and `codesign --verify --strict` clean. The visual
  review in the packaged shell was **not** done: `open` is not permitted in
  this sandbox.

Run pnpm with `HOME=$PWD/.pnpm-home`, and cargo with
`RUSTUP_HOME=$PWD/.rustup-home CARGO_HOME=$PWD/.cargo-home PATH=$PWD/.cargo-home/bin:$PATH`.

## What is done

- **Minted pools** - `docs/adr/0006-minted-pools.md` is the design, and
  `crates/drypt-amm/src/custody.rs` is the executable model. A minted pool is a
  program-owned note holder: the owner tag and nullifier key derive from
  `(pair, rule)`, so no secret owns the pool and the rule authorises a spend.
  The genesis split is a `Mint` whose commitment is the pool's first note,
  followed by a renounce, so the whole supply is held by no one. Reserves are
  many `u64` notes (a WAD reserve is a `u128`), swaps carry spent notes with
  their nullifiers and created notes, and `MintedPool::replay` re-derives a
  witness from the prior state. No LP shares: a minted pool grows by fees and
  donations only.
- **Attestation finality (consensus core)** -
  `crates/drypt-consensus/src/finality.rs`: ML-DSA attestations over
  `chain_id ‖ block`, strict >2/3 quorum certificates, a forward-only bounded
  tracker. `Chain` keeps a finalized checkpoint: `insert` refuses any block
  that does not descend from it, `finalize` cannot move sideways or backward,
  and finality overrides fork choice by replaying the tip onto the finalized
  branch.
- **Live peer dialing** - `crates/drypt-cli/src/p2p.rs`: links report learned
  addresses to one supervisor, which persists each once and spawns a dialer for
  new ones while running. The peer book is capped at `MAX_PEERS`.
- **Desktop** - the DMG was rebuilt from the current tree.

## What remains, in priority order

1. **Finality, node half.** The running node is still a linear ledger
   (`crates/drypt-node/src/lib.rs`) that never reorgs. It needs: `Node` over
   `Chain` (the block log replays branches, the commitment index rebuilds on a
   reorg, and the asset registry separates chain-issued entries from sandbox
   ones), then common-ancestor sync (the sync is height-based today, so a
   follower cannot switch branches), then the attestation wire message and the
   `drypt serve` plumbing that calls `Chain::finalize`.
2. **Shielded AMM, the rest.** The AMM as chain state (a block section and
   root like the mints), the genesis split wired into mint/renounce, and the
   swap circuit under G0. The invariant in ADR 0006 is the statement to prove.
3. **Open validator set.** Joining, leaving and note-backed stake accounting;
   then stake-weighted quorums in finality instead of one-validator-one-vote.

## Copy/paste prompt for a fresh session

> Continue drypt in god mode. Repo root: this workspace. Read TODO.md, then
> docs/handoff-2026-12-13-minted-pools.md, docs/network.md and AGENT.md.
> State: minted-pool custody (ADR 0006 + crates/drypt-amm/src/custody.rs),
> consensus attestation finality (crates/drypt-consensus/src/finality.rs plus
> a finalized checkpoint in Chain) and live peer dialing are landed; the DMG
> was rebuilt. No remote: commit locally, never push.
> Next, in order: (1) make the node fork-aware over Chain, then
> common-ancestor sync, then the attestation wire/plumbing so a follower
> refuses to leave a finalized branch; (2) the AMM as chain state and the
> genesis split; (3) the open validator set with note-backed stake.
> Keep the gate green: cargo test --workspace, clippy -D warnings, and
> HOME=$PWD/.pnpm-home pnpm -C portal test/typecheck/build; rebuild wasm only
> when crates/drypt-wasm changes. Controls: HANDOFF.md has a pre-existing
> uncommitted edit that is not part of the work.

---

## 2026-12-13 - the premium pass (Obsidian vault)

### The mandate

The owner's brief, recorded in substance:

> When a user experiences drypt, they should not feel like they are on another
> boring carbon copy application. This is where their life's currency lives,
> the premium dollar sign of existence, and it needs a premiere treatment. The
> UI gets the job done but does not feel like managing lifeblood - it feels like
> toying with a demo of a demo. Refine it into a work of art while advancing the
> technology years into the future, as drypt is post-quantum in design. Develop,
> after auditing the entire system, a platform that becomes the universal
> standard in money management and asset holding.

### Decisions

Asked as a multiple-choice questionnaire; the owner answered:

| Question | Decision |
| --- | --- |
| Where the work lands | The drypt portal in this repo. "daloop" was resolved with the owner as the portal, implemented as a loop. |
| Visual direction | **Obsidian vault** - keep the dark-blue DNA, engrave the surfaces, reserve light for value, make the gates feel like vault doors. |
| What Home leads with | **Identity account header** (@handle, address, session state) **plus activity**. |
| Scope | Design system + shell + Home + unlock gates. |

The owner asked for premium treatment rather than a greenfield platform.
drypt is local-only by decision (no remote), so all of this is committed on
local `main` and nothing is pushed.

### The audit - why it read as a demo

- **Home measured custody, not money.** The first screen led with the count of
  sealed notes. Sealed notes carry no plaintext amount (`portal/src/notes.ts`),
  so the honest hero is the account and its receipts, not a fabricated balance.
- **Every surface had the same material.** Cards, tables, dialogs and empty
  states were all the same translucent white plate with a hairline
  (`portal/src/styles.css`, the old `.card`), separated only by type size.
- **Nothing was scarce.** The blue accent doubled as link, active nav, ok state
  and primary button, so no element could be the important one.
- **The front door was a form box.** The gate is the first impression and had
  no vault presence.
- **Chrome was flat.** No rule under the bar, the rail was a list of words, the
  footer was one sentence.
- **Native artifacts leaked through** in an otherwise bespoke app: the file
  picker, the checkbox and the header's LOCK button.

### What shipped

- **A design system in `portal/src/styles.css`.** Tokens for material (one
  canvas, three surfaces, one light), type roles, motion (`--ease`, fast/base/
  slow) and an `--engrave` light. Value is warm ivory (`--value`); the accent is
  protocol light and never paints a surface. Every existing token name
  survives, so no screen needed rewriting.
- **Engraved surfaces.** Cards are a hairline plus a faint top light over
  darkness; dialogs and popovers share one shadow recipe; chips are state lamps
  (a square of currentColor plus a mono caption), not filled pills.
- **The shell.** A rule under the top bar, a numbered rail (`01`-`07`) whose
  active item is a light bar rather than a gradient fill, a split footer, and a
  real keyboard skip link that focuses the screen without changing the route
  (`portal/src/main.ts`).
- **Home, recomposed** (`portal/src/screens/home.ts`): an account header
  (`@handle`, view/spend keys, live session chip), the droplet seal, a recent
  activity ledger, a numbered index with arrows, and the audit seal. The ledger
  resolves asset symbols from the node when it answers and degrades to bounded
  ids when it does not - the node chip already owns outage reporting.
- **`portal/src/activity.ts`** and `portal/tests/activity.test.ts`: registry
  resolution, per-asset decimals, relative dating, counterparty shortening and
  the newest-first slice - pure, so Home only lays out what it is given.
- **Vault doors.** The gate is a plate with a seal (the droplet inside two
  engraved rings) over a seam of light down the middle of the dark; the
  identity gate, tour and glossary share the material.
- **Details.** The command palette is a command line (borderless input, group
  hints, a light bar on the active row); the file picker and checkboxes are
  styled controls; the droplet's ring colors moved from the old aquamarine to
  the ivory/blue palette (`portal/src/droplet.ts`); the boot fallback in
  `portal/index.html` matches the shell.

### Verified

- `HOME=$PWD/.pnpm-home pnpm -C portal test` - **104 tests, 0 failures** (99
  before; 5 new in `portal/tests/activity.test.ts`), including the typeface gate.
- `pnpm -C portal typecheck` - clean.
- `pnpm -C portal build` - green (41.03 kB CSS / 8.55 kB gzip).
- Live headless-Chrome pass against Vite and the current node on 8788: vault
  gate, identity gate, first-run tour, Home, Wallet, Market, command palette,
  node panel and Settings were each rendered and reviewed, and the defects
  found that way (native LOCK background, unstyled file picker, native
  checkboxes) were fixed. No console errors were observed in the pass.

### What remains - the universal-standard horizon

Honest next slices, in order, because the premium feel must sit on real money
state:

1. **Holdings on every screen.** The Wallet session already opens notes and
   sums them per asset (`portal/src/screens/wallet.ts`, `renderHoldings`).
   Publish that map into a shared store (beside `portal/src/session.ts`) so the
   account header can show a real balance on Home and in the shell, masked by
   the existing hide setting. This is the single change that turns the header
   from an identity into a net-worth line.
2. **A statement, not a list.** A per-asset ledger with a running balance from
   opened notes, exportable as a signed receipt - the thing a holder trusts
   more than a toast.
3. **Profiles at the top.** Multi-profile custody exists (`portal/src/custody.ts`);
   the header should switch profiles, not just display one.
4. **Unlock as a key, not a form.** Desktop already has the Keychain path
   (`desktop/src/vault.rs`); make it the first door and the phrase the recovery
   door on every platform.
5. **Proof surfaces.** Asset marks are sealed to their ids and mint records are
   signed; surface that provenance in place (a seal beside the number) instead
   of only in the glossary.
6. **Density check on the remaining screens.** Create, Stable and Network were
   not re-composed this pass; they inherit the system and were spot-checked,
   but each deserves its own read.

### Copy/paste prompt for a fresh session

> Continue drypt in god mode. Repo root: this workspace. Read TODO.md, then
> docs/handoff-2026-12-13-minted-pools.md (the 2026-12-13 premium pass
> section), docs/product-spec.md and AGENT.md.
> State: the Obsidian-vault design system is in portal/src/styles.css; the
> shell is numbered and has a skip link; Home is an account header plus an
> activity ledger (portal/src/activity.ts); the gates are vault doors. The
> portal gate is green: 104 tests, typecheck and build.
> Next, in order: (1) publish Wallet holdings into a shared store so the
> account header shows real balances everywhere; (2) a per-asset statement with
> an exportable signed receipt; (3) profile switching in the header; (4) the
> Keychain-first unlock path; (5) proof seals beside numbers.
> No remote: commit locally, never push. Keep the gate green.
