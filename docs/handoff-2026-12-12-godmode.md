# Handoff · 2026-12-12 · market, mint marks and handles

Pick up in `/Volumes/stalphXO/2026/thaypley-workspaces/drypt` on `main`. Read
`TODO.md` first; this file records what the last session proved and what is
still open.

## What landed

- **Signed @handle directory** - `POST /directory` (status, lookup, register,
  reset). A claim signs the canonical handle plus the receiving address with a
  key derived from the wallet's spend seed. The node verifies it and enforces
  one owner per handle. Journaled in `sandbox.jsonl`; no consensus change.
  - `drypt-rpc::normalize_handle`, `handle_claim_message`
  - `drypt-wallet::Wallet::sign_handle`
  - wasm `WasmWallet.handle_claim`
- **Mint marks** - `POST /asset {"action":"mark", ...}` stores an image sealed
  to the asset id (AES-GCM) and signed by the issuer over the asset id and the
  sealed hash. `AssetView` in the asset sandbox carries `mark` per asset.
  - `drypt-asset::mark_message`
  - wasm `sign_mark`
  - `portal/src/mint-mark.ts` (seal/open, square PNG shrink, SVG mark)
  - `portal/src/qr.ts` (byte mode, M/H, versions 1-10, no dependency)
- **Market screen** - searchable minted registry, per-asset stats, decrypted
  mark + scannable code, detail panel, guided pool creation, exact-math
  quote/swap and liquidity. `#/trade` is a legacy alias for `#/market`.
- **Create screen** - four-step mint wizard with a local file picker; the issuer
  seed stays in the page.
- **Wallet** - one session unlock shared by every screen (`portal/src/session.ts`),
  a portfolio with holdings by asset, receive/send, @handle claim, and the
  existing spend/change custody.
- **Desktop** - a node already on the configured port is reused only when it
  advertises the current API level and answers tokenless; otherwise the bundled
  sidecar starts on the next free port for that launch. Titlebar double-click is
  left to Tauri's drag-region handler (the portal's second handler toggled it
  straight back). The node's `/health` now reports `api`, and the portal refuses
  an older node instead of showing ONLINE.

## Verified in the last session

- Rust workspace: **249 tests, 0 failures**; `clippy -D warnings` clean.
- Desktop: **23 tests**; clippy clean.
- Portal: **61 tests**; `tsc --noEmit` clean; production build 111 kB JS.
- `pnpm wasm:check` on the rebuilt release bundle: spend, mint, @handle claim,
  mark signature.
- QR output decoded by Chrome's BarcodeDetector (macOS Vision), both plain and
  with the center logo.
- Live headless-Chrome E2E against `drypt serve` on 8797: vault creation,
  `@e2e` claim, SOLR registration + 1000 mint + mark, Market detail (mark
  decrypted), DRYPT/SOLR pool 100/100, quote, swap (reserves 101 /
  99.0128…), Stable open/deposit/borrow (100 collateral, 50 DRIP, 200%), and a
  six-screen sweep with **zero console errors**. The minted SOLR note survived
  a reload in wallet custody.

## Open

- **External audit** of `drypt-crypto` and the stable-unit math. Externally
  blocked; the brief is `docs/audit-scope.md`.
- **Live window check** of double-click maximize in the packaged app. The
  duplicate handler is gone and Tauri's drag-region handler is the one path,
  but it needs a human double-click on the built `.app`.
- **`drypt://` link registration** - the mint mark encodes
  `drypt://asset/<id>`. Camera apps show it; opening it needs a deep-link
  registration (desktop `Info.plist` / a future mobile app). The in-app link
  `#/market?asset=<id>` works today.
- A stale `drypt serve` may still own `:8787` on this machine. The desktop shell
  now routes around it; quitting the old process returns the app to 8787.

## Gates

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
(cd desktop && cargo test && cargo clippy --all-targets -- -D warnings)
(cd portal && HOME=$PWD/../.pnpm-home pnpm test && pnpm typecheck && pnpm build)
pnpm wasm:check
```
