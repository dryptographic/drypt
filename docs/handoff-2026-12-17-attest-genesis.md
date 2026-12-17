# Handoff 2026-12-17: the attest contract and genesis identity

Status: the plan from the 25 answered questions is implemented and committed
locally on `feat/molecular-network`. Nothing is pushed: this sandbox cannot
push (see below).

## What landed this session

**Code**

- `drypt-rpc`: `Request::Attest { attestation }` and
  `Response::Attested { height, finalized_height }`; `API_LEVEL` is 5.
- `drypt-node`: `Request::Attest` decodes one canonical attestation and relays
  it through the existing tracker. A quorum advances the finalized head, an
  attestation for a block the node does not hold is ignored, and malformed
  input is `-32602`. `genesis_digest()` and `check_genesis(expected)` expose
  the network identity.
- `drypt-consensus`: `genesis_digest(chain_id, &ValidatorSet)` hashes
  `drypt/genesis/v1` over the chain id and the validator keys in commitment
  order.
- `drypt-cli`: `drypt serve --genesis-digest HEX` (or `DRYPT_GENESIS_DIGEST`)
  refuses to serve on a mismatch, and the serve banner prints the digest a
  ceremony publishes.
- `portal`: `wire.ts` mirrors the level-5 contract (`attest` request,
  `attested` response, strict decoder) and `rpc.ts` requires API 5.
- `crates/drypt-node/tests/finality.rs`: the relay completes a 2-of-2 quorum,
  the head survives a restart, a malformed attestation is a parameter error,
  and an unknown block is never finalized.

**Docs**

- `plan-state.md` rows 26-28 (28 records `peers` on status as dropped: the
  peer book lives in the CLI's p2p layer, and threading it through
  `ServeState` for a cosmetic count is not a justified seam).
- `deploy/testnet/README.md`: API 5, attested finality, `blocks.log` and
  `finalized.log`, and the genesis ceremony.
- `claims.md`: finality is now `implemented`; the genesis-identity claim is
  registered.
- `TODO.md`: the session's entry.
- `audit-scope.md` and `audit-snapshot.sha256`: re-pinned at HEAD, with the
  `992560e..HEAD` delta recorded (governance joined the workspace; the stable
  engine gained `RISK_PARAMETERS` and `Margin`; no existing function removed).

## Verified this session

- `cargo test --workspace`: exit 0, every suite 0 failed.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- `cargo test --manifest-path desktop/Cargo.toml`: 27 passed.
- `pnpm -C portal typecheck` and `pnpm -C portal test`: 161 passed.
- `scripts/repro-check.sh`: reproducible (`drypt-cli` debug binary digest).
- `shasum -a 256 -c docs/audit-snapshot.sha256`: 11/11 OK after the re-pin.

## Remaining, in order

1. **Attestation exchange over the peer wire** (`crates/drypt-cli/src/p2p.rs`).
   The contract relays attestations, but validators still cannot share them
   over p2p, so a multi-validator network cannot reach quorum on its own.
2. **Reorg support in the running node.** The block tree in `drypt-consensus`
   has finality-aware fork choice; the node is linear and applies tip
   extensions only.
3. **The genesis ceremony at testnet.** The check and the published-digest
   workflow exist; the actual ceremony is a network-launch act.
4. **G0.** I3 light-client non-inclusion, and the 1 MiB per-block proof budget
   enforced in the ledger path.
5. **Open validator set** from chain state, then slashing after stake.
6. **Attestation keys resolved from chain state** (they are configured today).
7. **External audit of the money path** after G1 (two engagements: crypto now,
   money path later).

## Copy/paste (your shell)

```bash
cd /Volumes/stalphXO/2026/thaypley-workspaces/drypt
git log --oneline -5
git push origin feat/molecular-network
```

Then, if the branch should land on `main`:

```bash
gh pr create --repo dryptographic/drypt --head feat/molecular-network --fill
```
