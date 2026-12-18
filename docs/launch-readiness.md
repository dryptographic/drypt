# Launch readiness

_2026-12-14. What can ship, what cannot, and the evidence for each answer. The
constitution is [`docs/dryptographi-manifest.md`](dryptographi-manifest.md);
its gates G0-G5 are the launch decision, not a marketing checklist._

## The one-line answer

A **public testnet, the web portal and the desktop build** can ship tomorrow.
A **money launch** cannot: the proof gate, authenticated consensus, the external
audit and the USD rail are open. drypt is a devnet, and the honest launch is a
devnet launch with a real network behind it.

## Gate scorecard

| Gate | Requirement | State | Evidence | What closes it |
| --- | --- | --- | --- | --- |
| **G0** | Proofs I1-I3: spend authorisation, range + conservation, non-inclusion | **Not met** | `README.md` status table: I1/I2 not implemented, I3 prototype. `docs/dryptographi-manifest.md` Article 14 | A post-quantum-plausible proof system (ADR 0002) in the ledger path |
| **G1** | Authenticated consensus | **Partial** | Producer seals, PoA rotation, chain id, peer sync (`docs/network.md`); the node tracks attestation finality (it attests what it applies, persists the finalized head and refuses blocks at or below it), but attestations are not exchanged over the peer wire | Attestation exchange, then an open validator set |
| **G2** | External audit of the whole money path | **Not met** | `docs/audit-scope.md` is an internal package for `drypt-crypto` + `drypt-stable`; no auditor engaged | An outside auditor, a scope covering the money path, public findings |
| **G3** | Multi-node testnet | **Ready to deploy** | `deploy/testnet/` runbook + unit, peer sync and peer book, DNS seeds, web deploy kit (`deploy/web/`) | Running the nodes and publishing the seeds |
| **G4** | USD as an imported asset, never a promise | **Not met** | The stable unit is USD-denominated credit (`crates/drypt-stable`) | A real rail and reserve accounting |
| **G5** | Launch | **Blocked by G0-G2, G4** | This document | The gates, in order |

## What "fully functioning" means tomorrow

The testnet drop, not a money launch:

- one producer node and at least one seed, on `--chain-id testnet`, with the
  producer set fixed and peer sync working;
- the web portal served same-origin over TLS, the desktop DMG alongside it;
- a visitor can create a vault, take a handle, mint a coin with a mark, open a
  pool, swap, drive the stable sandbox, browse the chain, and see the waves,
  against **test funds**, with the unaudited-devnet notice on screen;
- `blocks.log` survives a restart, and `/health` plus height are monitored.

## Readiness checklist

### Code gates (must all be green)

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
(cd desktop && cargo test && cargo clippy --all-targets -- -D warnings)
(cd portal && HOME=$PWD/../.pnpm-home pnpm test && pnpm typecheck && pnpm build)
scripts/repro-check.sh
shasum -a 256 -c docs/audit-snapshot.sha256
```

### Deploy

- [ ] Release binary built and installed (`cargo build --release -p drypt-cli`).
- [ ] `/var/lib/drypt` owned by `drypt`, mode 0700; chain backed up.
- [ ] `/etc/drypt/node.env` mode 0600 holds the producer seed; the seed is not
  in the repository, the shell history or the portal bundle.
- [ ] `--chain-id testnet`, fixed `--producer` set, one key per node.
- [ ] Public `8788/tcp` for P2P; the HTTP API on loopback behind Caddy.
- [ ] `seed1/seed2.drypt.network` resolve to the seeds.
- [ ] Web portal built with an empty endpoint and served same-origin
  (`deploy/web/`), or a split origin with `--cors-origin`.
- [ ] `/health`, `status.height`, and a follower catching up all verified.
- [ ] Uptime check on `/health` and height; the unit restarts on failure.

### Security posture

- [ ] The public API has no bearer token (a token in a public bundle is not a
  secret); any private node sets `DRYPT_SERVE_TOKEN`.
- [ ] The CORS allowlist is exact, never `*`.
- [ ] TLS on both web and node hosts; CSP in `deploy/web/Caddyfile`.
- [ ] No telemetry, no accounts, no third-party scripts in the bundle.
- [ ] The unaudited-devnet notice is visible (the Home seal already carries it).

### Docs and legal

- [ ] `README.md` status table matches reality.
- [ ] The manifest, audit brief, `SECURITY.md`, `CONTRIBUTING.md`,
  `GOVERNANCE.md`, `CODE_OF_CONDUCT.md`, `TRADEMARK.md`, `LICENSE`.
- [ ] [`docs/network.md`](network.md), [`docs/run-a-node.md`](run-a-node.md),
  [`docs/mirroring.md`](mirroring.md).

### Repository

- [ ] GitHub `dryptographic/drypt`, public for the contest, pushed.
- [ ] GitHub About, pasted by hand: description _Post-quantum money built from
      notes and hashes: commitment ledger, shielded notes, stable unit, AMM,
      portal and desktop shell on ML-KEM-768, ML-DSA-65 and BLAKE3._ and topics
      `post-quantum`, `cryptography`, `rust`, `ml-kem`, `ml-dsa`, `blake3`,
      `wallet`, `ledger`, `amm`, `tauri`.
- [ ] Release tags pushed with the commits.
- [ ] twigpine mirror only when the tree is published there (not yet).

The organisation is `dryptographi` (GitHub login `dryptographic`). The git
remote keeps the URL that resolves today; after an organisation rename on
GitHub, the old URL redirects and the remote can be pointed at the new one.

## Audit engagement

The decision is to engage an external auditor now for the money path. What
exists is the internal package, [`docs/audit-scope.md`](audit-scope.md), pinned
by [`docs/audit-snapshot.sha256`](audit-snapshot.sha256): scope, trust model,
invariants C1-C8 and S1-S8, findings F1-F5 fixed, notes N1-N10, and questions
for the auditor. The pin was found stale on 2026-12-14 (two in-scope files had
drifted since the previous pin at `55ff837`) and now verifies 11/11; the exact
delta is recorded in the brief, and an auditor should still check it.

Two honest gaps before an engagement:

1. **Scope**: the package covers `drypt-crypto` and `drypt-stable`. The manifest
   requires the whole money path: the ledger, the node, the wallet, portal
   custody, the issuance rule, the consensus producer. Either extend this brief
   or run two engagements.
2. **Engagement**: a human must choose a firm and send it. Nothing in this
   workspace can email an auditor; the next action belongs to the operator.

What to send: the pinned snapshot, the brief, the manifest, a reproducible
build (`scripts/repro-check.sh`), and the question list. Until an auditor has
reported, no launch may call itself audited.

## Decision log

| Decision | Choice |
| --- | --- |
| Launch scope | Public testnet + web portal now; money after G0-G2 |
| Audit | Engage an external auditor now for the money path |
| Repository | GitHub `dryptographi/drypt`, private |
| Mirror | None yet; GitHub authoritative when twigpine is added |
| Naming | drypt = product, dryptographi = organisation, drypto = currency, d = mark |
