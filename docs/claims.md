# Claims and their evidence

Status: 2026-12-17. Rule: a claim lives here only with evidence. A claim
without evidence is removed, not softened. Marketing may use only rows marked
`implemented`, and never the word "quantum" except as "post-quantum".

This registry records where a claim is evidenced; it does not claim the suite
was run today.

| Claim | Status | Evidence |
|---|---|---|
| Post-quantum primitives: ML-KEM-768, ML-DSA-65, BLAKE3 | implemented | `docs/dryptographi-manifest.md:35-50`; `crates/drypt-crypto` |
| One RPC contract serves every surface | implemented | `crates/drypt-rpc/src/lib.rs`; `portal/src/wire.ts:1-12`; pinned by `portal/tests/wire.test.ts` |
| Private transfers: notes and nullifiers, no public link | implemented at the ledger level | the note view deliberately omits spend status (`crates/drypt-rpc/src/lib.rs:172-183`); full unspentness privacy (I3) is research |
| A rejected block changes nothing | implemented | validate on copies, persist before commit (`crates/drypt-node/src/lib.rs:713-736`) |
| Networks never merge | implemented | `network_id`; a data directory from another network fails closed (`crates/drypt-node/src/lib.rs:225-251`) |
| Attestation finality exists | implemented | `crates/drypt-consensus/src/finality.rs`; the node attests what it applies, persists the head and refuses blocks at or below it (`crates/drypt-node/src/lib.rs`); relayed over the contract as `Request::Attest` and pinned by `crates/drypt-node/tests/finality.rs` |
| A chain id alone does not identify a network | implemented | `genesis_digest` commits to the chain id and the validator set (`crates/drypt-consensus/src/finality.rs`); `drypt serve --genesis-digest` refuses a mismatch (`crates/drypt-cli/src/lib.rs`) |
| The chain has no reorg | implemented by limitation | the node applies only tip extensions; the block tree in `drypt-consensus` supports reorg |
| Value conservation (I1) | research | specified in `docs/adr/0003-value-conservation.md`; no circuit verifies it yet (`docs/dryptographi-manifest.md:74-79`) |
| Notes are spendable without proving a bad nullifier (I2) | research | `docs/dryptographi-manifest.md:74-79` |
| Light clients verify their own money (I3) | research | linear nullifier set (`docs/dryptographi-manifest.md:168-175`) |
| Reproducible builds | tooled | `scripts/repro-check.sh` |
| The security review is pinned | tooled | `docs/audit-snapshot.sha256`; `docs/audit/` |
| No token sale, no KYC desk, no EVM clone | policy | `docs/dryptographi-manifest.md:136-148` |

## Removed

- "Quantum-native": drypt is post-quantum. Its primitives are classical; it is
  built to survive a quantum adversary, not to compute with one.
- "Telemetry-free": no evidence has been recorded here yet. It stays out until
  a test or a config pins it.
