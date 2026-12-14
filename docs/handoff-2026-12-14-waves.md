# Handoff · 2026-12-14 · the dryp wave, the web kit and launch readiness

Pick up in `drypt` on `main`. Read `TODO.md` and
[`docs/launch-readiness.md`](launch-readiness.md) first; this file records what
this session proved and what is still open.

## What landed

- **Observed-at block metadata, with no consensus change.** A `blocks.log`
  line is now `<unix_ms> <hex block>`; a legacy bare-hex line still replays
  with no time. `Node` keeps the arrival time beside each block,
  `BlockHead.observed_at` carries it on the wire, and `/health` reports
  `height` and `last_block_at`. A header still has no clock, and the block id
  never commits to the time.
- **The asset series RPC.** `{"method":"series"}` returns, per registered
  non-native asset, the minted-supply history re-derived from the block log
  (`AssetSeries` with `id`, `symbol`, `decimals`, and `SeriesPoint`s capped at
  128). No index is trusted: a restart cannot change it.
- **The dryp wave.** `portal/src/wave.ts` is the mark math and SVG renderer;
  `portal/src/wave-data.ts` the adapters (chain flow, block activity, per-asset
  supply, wallet flow, pool price); the Market's observatory panel has five
  switchable layers and one supply waterline per minted asset. The concept and
  its refusals are in [`docs/dryp-wave.md`](dryp-wave.md). Verified visually in
  headless Chrome against the real renderer.
- **Configurable CORS for a deployed web portal.** `--cors-origin ORIGIN`
  (repeatable) and `DRYPT_CORS_ORIGINS` add to the allowlist; `*` is rejected,
  the origin is echoed only on an exact case-insensitive match, and the
  localhost dev origins stay debug-only. The default allowlist is unchanged.
- **A web deploy kit.** `deploy/web/Caddyfile` serves the built portal and
  reverse-proxies the API on one origin (no CORS, no token in the bundle), with
  a CSP that mirrors the app's own meta. `deploy/web/README.md` covers the
  split-origin case too.
- **Operator and launch docs.** [`docs/run-a-node.md`](run-a-node.md) (laptop vs
  VPS, funding), [`docs/mirroring.md`](mirroring.md) (GitHub authority,
  twigpine backup), [`docs/launch-readiness.md`](launch-readiness.md) (the gate
  scorecard).
- **The audit pin was stale and is re-pinned.** `shasum -c` failed on
  `Cargo.lock` and `crates/drypt-crypto/src/lib.rs`; the whole drift since the
  old pin (`55ff837`) is a lockfile edge change and a test-only `draft()` call,
  recorded in `docs/audit-scope.md`. The pin now verifies 11/11.
- **Naming.** `drypt` is the product, `dryptographic` the organisation, `drypto`
  the currency, `d` the mark. `TRADEMARK.md` names the org; the testnet unit's
  Documentation URL points at `github.com/dryptographic/drypt`.

## Verified

- `cargo test --workspace` - exit 0, every crate's suite green.
- `cargo clippy --workspace --all-targets -- -D warnings` - exit 0.
- Desktop: `cargo test` 23 passed; `cargo clippy --all-targets -- -D warnings`
  exit 0.
- Portal: `pnpm test` 115 passed; `pnpm typecheck` and `pnpm build` green.
- `shasum -a 256 -c docs/audit-snapshot.sha256` - 11/11 OK.
- Focused: `drypt-node` 22 unit + 3 fuzz; `drypt-rpc` 7 unit + the wire
  fixture; `drypt-cli` 26 unit + 3 fuzz.
- The wave renderer was compiled from the real `wave.ts` and screenshotted in
  headless Chrome (droplet marks, zero rule, axis order, empty state), and the
  production bundle contains the panel and its styles.

## Blocked / open

- **The GitHub org push is blocked, not done.** `dryptographic` exists, but the
  available token has no admin access to it:
  `POST /orgs/dryptographic/repos` answered **403 "You need admin access to the
  organization"**. The local `gh` config is unreadable in this sandbox and there
  are no SSH keys. On a machine with org access:

  ```sh
  gh repo create dryptographic/drypt --private --source=. --remote=origin
  git push -u origin main
  ```

- **twigpine mirror: none yet**, by decision. When ready, follow
  [`docs/mirroring.md`](mirroring.md): GitHub is authoritative, twigpine is
  fast-forwarded, and the heads are compared after every push.
- **External audit: not engaged.** The brief is `docs/audit-scope.md`; the
  decision is to engage now for the money path, but a human must choose a firm
  and send it. The current brief covers `drypt-crypto` and `drypt-stable` only;
  the manifest's money-path gate needs more scope.
- **Launch gates G0, G2, G4 are not met and G1 is partial** - see
  `docs/launch-readiness.md`. A testnet + web portal can ship; a money launch
  cannot.
- **Heartbeat blocks: recommended against for now.** The chain produces only
  when the mempool has entries (`Sequencer::produce`), while the network stays
  alive through tip announcements, peer exchange and the persisted peer book.
  A heartbeat is a consensus change that writes empty blocks forever; the
  monitor fields on `/health` are the honest first step. If wanted later, gate
  it behind an explicit `--heartbeat-seconds` flag and a G1 design.

## Next session

- [ ] Push to `dryptographic/drypt` once the org token has access.
- [ ] Deploy the testnet node and the web portal from `deploy/web/`.
- [ ] Extend the audit brief to the whole money path, then engage the auditor.
- [ ] Decide on heartbeat blocks after G1, not before.
- [ ] twigpine mirror when the tree is ready to publish there.
