# Node roles

Status: 2026-12-17. What a node can be, what each role verifies, serves and
stores, and what a phone can honestly be. Grounded in `docs/run-a-node.md`.

| Role | Verifies | Serves | Stores | Today |
|---|---|---|---|---|
| Producer (validator) | every block against chain state; seals only in its turn | blocks, RPC | `blocks.log` | exists: fixed-set PoA, round-robin turns |
| Seed | the chain it relays | block windows, peer discovery | `blocks.log` | exists: `deploy/testnet/seeds.txt` |
| Follower | the producer seal against the validator set | nothing (dials out) | `blocks.log` | exists: works behind CGNAT |
| Desktop sidecar | same as follower | local RPC to the app | the desktop data directory | exists: stops when the app quits |
| Light client | a payment, without the chain | nothing | nothing | does not exist: I3 is required for v1 |

## Facts that keep this honest

- A home laptop behind CGNAT is a follower, not a seed
  (`docs/run-a-node.md:17-37`).
- Running a node earns nothing today (`docs/run-a-node.md:104-123`); grants and
  sponsorship are the planned path until stake-weighted PoS gives a fee share.
- A phone can be a light client only after I3; it cannot hold the chain.
- Finality: validators attest; a follower trusts the certificate. The tracker
  and fork-choice enforcement exist in `drypt-consensus`
  (`crates/drypt-consensus/src/finality.rs`, `chain.rs:203-212`); the running
  node does not attest yet.
- A role is a capability, not a badge (ADR 0019): one node may verify, store,
  relay and attest at once.
