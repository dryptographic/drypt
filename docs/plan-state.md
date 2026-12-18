# Plan state

The memory of the [plan loop](plan-loop.md). Status: `done` (verified),
`open` (not started), `blocked` (needs a human), `dropped` (deliberately not
doing, with evidence).

| # | Item | Status | Check / note |
|---|---|---|---|
| 1 | Directory journal replay wipe | done | `cargo test -p drypt-cli --lib directory` · a refused reset is not journaled, and an old journal's reset can no longer clear handles (`a_refused_directory_reset_can_never_wipe_on_replay`) |
| 2 | Desktop secret allow-list + debug-only devtools | done | `cargo test --manifest-path desktop/Cargo.toml` (26 pass) · `cargo check --release --manifest-path desktop/Cargo.toml` · the page can no longer name `vault.*`; reset goes through `vault_forget`; the devtools feature is gone and the titlebar button with it |
| 3 | Node chip reports contract failures | done | `pnpm -C portal typecheck` · a `degraded` phase (warn) carries the RPC reason instead of a green "online" |
| 4 | Typed RPC failure | done | `pnpm -C portal typecheck` · `RpcFailure.code` + `rpcDetail` from `RpcCode`; consumed in the wallet's import, lookup and send paths |
| 5 | Node token out of plaintext localStorage | done | `pnpm -C portal test` (settings migration) · legacy token migrates to the keychain on desktop or the session in a browser; the settings probe now hits `/rpc` |
| 6 | Settings: per-section save, guarded profile delete | done | `pnpm -C portal typecheck` · separate Save buttons; deletion is armed and offers a sealed per-profile export |
| 7 | Create: whole coins vs base units | done | `pnpm -C portal typecheck` · one conversion at mint; the 64-bit bound applies to base units; a published mark survives a later failure |
| 8 | Market: independent slices, per-card feedback | done | `pnpm -C portal typecheck` · `Promise.allSettled` over pools/registry/rewards; swap, stake and liquidity each own their feedback; armed buttons disarm on a pair change |
| 9 | Watch lifecycle | done | `pnpm -C portal test` (watch: 4 pass) · `clearWatchAccount`, a Forget button, no saved view key in the DOM, import form hidden while watching |
| 10 | Wallet order and defaults | done | `pnpm -C portal typecheck` · Receive → holdings → activity → Send → contacts → directory; no prefilled amount; a Max control; keys wrap |
| 11 | Navigation | done | `pnpm -C portal typecheck` · Welcome is a hidden route, Home is the launch route, the rail has no sequence numbers |
| 12 | Type split and contrast | done | `pnpm -C portal test` (font) · STALPH on display only; `--faint` raised to about 5.1:1 |
| 13 | Web CSP | dropped | `portal/src/wasm.ts:147-149` imports a blob-URL module at runtime, so `script-src blob:` is load-bearing; split-origin nodes (`deploy/web/README.md` §2) need `connect-src https:`; `frame-ancestors` cannot live in a meta and is already in `deploy/web/Caddyfile:27` |
| 14 | Sandbox fixture from the Rust handlers | done | `cargo test -p drypt-cli --test sandbox_fixture` · `pnpm -C portal test` decodes `crates/drypt-cli/tests/fixtures/sandbox.json` |
| 15 | Creator coin page | done | `pnpm -C portal build` · `#/asset/<id>` at `portal/src/screens/coin.ts`, linked from Market rows and the Create success state |
| 16 | Plan loop | done | this file and `plan-loop.md` exist |
| 17 | Typed Tauri bridge instead of `withGlobalTauri` | done | `pnpm -C portal typecheck` · `desktopInvoke()` in `portal/src/desktop.ts` is the one typed bridge over `__TAURI_INTERNALS__.invoke` (what `@tauri-apps/api` wraps); `withGlobalTauri` is off and `the_tauri_global_is_not_injected` pins it |
| 18 | Rebuild the macOS bundle | blocked | `pnpm dist` rebuilt `dist/Drypt.dmg` (signed, final portal embedded, release shell without the devtools feature). The remaining `⌘⌥I` launch check needs a human: this shell cannot even `open` an app outside the workspace (OS sandbox), so the app cannot be driven from here |
| 19 | Screen-level tests for the DOM changes | done | `pnpm -C portal test` (140 pass) · `tests/dom.ts` (happy-dom + per-route fetch stubs) drives coin-page, market-slices and wallet-watch tests; a test-only resolve hook (`tests/loader.mjs`) lets Node import the portal's extensionless modules |
| 20 | Network view: the water cycle, always open | done | `pnpm -C portal test` · `portal/src/droplet.ts` draws the five strata, condensing H2O triplets and rising mist with no toggler; a labelled static SVG under reduced motion (ADR 0010) |
| 21 | Molecular language + Learn under System | done | `pnpm -C portal test` (learn) · `portal/src/molecules.ts`; `screens/learn.ts` at `#/learn` (alias `#/welcome`), listed beside Settings, linked from Help and Settings |
| 22 | Staking per asset, held-note picker, frozen notes | done | `cargo test -p drypt-cli` · `pnpm -C portal test` · `stake_lanes_are_per_asset_and_a_note_stakes_once_across_them`; lanes in `drypt-cli/src/lib.rs`, the `stakes` slot in `portal/src/stakes.ts`, the Market picker |
| 23 | Navigation: top on tab, back/forward with scroll | done | `pnpm -C portal test` (navigation, swipe-nav) · `portal/src/navigation.ts`, `swipe-nav.ts`, `swipe-indicator.ts`; ⌘[ / ⌘] parity |
| 24 | Liquid details in the dead space | done | `pnpm -C portal build` · backgrounds only in `portal/src/styles.css`: waterline, card beads and meniscus, rail capillary, footer tide; no motion to gate |
| 25 | Protocol-level staking | open | needs spend-authorisation and conservation proofs, a ledger stake section with replay and finality, and wasm stake builders (ADR 0010) |
| 26 | O0: genesis identity | done | `cargo test -p drypt-cli` · `genesis_digest` commits to the chain id and the validator set (in commitment order); `drypt serve --genesis-digest HEX` (or `DRYPT_GENESIS_DIGEST`) refuses a mismatch, and the serve banner prints the digest a ceremony publishes |
| 27 | The `attest` contract method | done | `cargo test -p drypt-node --test finality` · `Request::Attest` relays one encoded attestation: a quorum advances the finalized head, an unknown block is ignored, malformed input is -32602. API level 5 |
| 28 | `peers` on status | dropped | the peer book lives in `drypt-cli/src/p2p.rs` and the node has no peer knowledge; carrying it would thread a p2p handle through a dozen `ServeState` literals for a cosmetic count. The chip keeps height + finalized |
| 29 | Governance portal view | blocked | `pnpm -C portal typecheck` unavailable here · no served surface: `drypt-rpc` has no governance method, `drypt-node` does not depend on `drypt-governance` and holds no registry, and ADR 0014 records no chain section, no activation at a consensus height, no portal view. The record type (`Governance`, `Proposal`, `Value`) and the stable-engine bridge are shipped and tested |

| 30 | Reorg support | done | `cargo test -p drypt-node` (`a_longer_branch_reorgs_and_the_log_is_rewritten`, `a_reorg_never_orphans_the_finalized_head`) · `BlockLog::rewrite` is an atomic temp+rename; `Node::reorg` keeps the shared prefix, replays the branch through the submission checks, refuses a fork below the finalized head, and drops any witness. The peer-sync side has no caller yet |
| 31 | Fork adoption in the link | done | `cargo test -p drypt-cli` (`a_follower_adopts_a_longer_branch`) · on a refused block the link fetches the peer's whole chain by height and calls `Node::reorg`; finality outranks fork choice. Certificate propagation landed later in row 32 |
| 32 | Attestation relay and certificate propagation | done | `cargo test -p drypt-cli` (`the_relay_is_bounded_and_deduplicated`) · every link shares one bounded, deduplicated relay and forwards what it has not sent; the node keeps the certificate behind its finalized head (`Request::Certificate`, API 7) and a link announces it once · `cargo test -p drypt-node --test finality` re-verifies the certificate
| 33 | Validator-set authority | in progress | ADR 0020 · delayed activation: the ledger keeps a bounded window of committed sets and exposes `active_validators()`, plus `with_genesis` for the ceremony (`cargo test -p drypt-ledger`, `a_validator_change_is_effective_only_after_the_delay`, `fbe184d`). The genesis block establishes the base set immediately, and the node's production authority (turn, tip check, `verify_producers`) reads the active set; the attestation quorum follows the active set with the keys the node holds and pauses finality when one is missing (`cargo test -p drypt-node`, `the_attestation_set_follows_the_chain_and_pauses_without_keys`; a chain-side key registry would distribute keys across a rotation). A genesis-seeding constructor was rejected: a set absent from the log cannot be replayed. Added `replay_reproduces_the_effective_set` and `a_stripped_validator_change_is_refused` (15 passed) The empty-set hole is closed (`82558b1`). Keys now ride the chain (ADR 0021 option B): `ValidatorChange::Add` carries the verifying key, so a rotation's attestations verify from chain state alone and the genesis digest is chain-derived, making two nodes with different key files agree (`cargo test -p drypt-node`, `the_attestation_set_follows_the_chain_and_pauses_without_keys`, `a_reopen_rebuilds_validator_keys_from_the_chain`, `the_genesis_digest_comes_from_the_chain_not_the_key_file`)

## Product decisions (2026-12-17)

Twenty-five open questions were answered; these are the defaults every later
doc cites.

- Identity: sovereign money for the personal web, money first and a
  decentralized web later; the technical descriptor is a post-quantum
  settlement substrate. Not web3.
- Citizen: the privacy-holding self-custodian. Desktop runs a node, web is a
  light client. The molecule language sits beside product terms, never in
  place of them.
- Language: "post-quantum" only. Never "quantum-native" or "thinks like
  quantum".
- Consensus end state: stake-weighted PoS after a PQ VRF; today PoA with
  attested finality. Validator set from chain state. 5% slashing on
  equivocation after stake.
- Proofs: 1 MiB per block. Light-client I3 is required for v1.
- Transport: pluggable, Tor first.
- Economics: one chain, many communities. Node operators get grants and
  sponsorship now, protocol fee share once stake exists. The stable unit stays
  sandboxed until G4. No tradable token ever; the native fee unit is drypto.
- Stewardship: no entity today; the idea is owned by no one and everyone.
- Product: desktop first, mobile light client later. Freeze new visual layers
  until G0/G1 close. The public wedge is "run your own node"; the technical
  claim is post-quantum money.
- Repo stays private until testnet; genesis ceremony at testnet.
  _Superseded 2026-12-18: the repository goes public for the Subquadratic
  Contextmaxxing Contest. The manifest's gates still govern a money launch._
- Audit: two engagements, crypto now, the money path after G1.
