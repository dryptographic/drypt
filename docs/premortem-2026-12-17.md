# Premortem

Status: 2026-12-17. Assume drypt is remembered in 2028 as a beautiful devnet.
Each row is one way that happened, the earliest signal it is happening, and the
prevention. L/I is likelihood/impact (H/M/L). Re-read this at every gate
(G0-G4); a row whose signal fires becomes a work item, not a paragraph.

| # | Failure | L | I | Early signal | Prevention |
|---|---|---|---|---|---|
| P1 | The molecule stays decorative: the story grows, the mechanism does not | M | H | The node HUD still shows only phase, height and chain (`portal/src/node-status.ts:22-34`); no capability metric exists | Define a molecule by capability (verify, store, relay, attest), show it, test it (ADR 0019) |
| P2 | Two oceans: no finality, so nodes settle on different branches and never converge | H | H | Equal-length forks; the docs disagree about finality; a follower cannot name a finalized block | Wire certificates into the node, persist them, refuse conflicts past finality; one truth in the docs |
| P3 | The proof gap never closes: I1/I2 stay research and the money is a promise | M | H | The circuit misses its size/time budget; the ledger verifies nothing (`README.md:60-61`, `docs/dryptographi-manifest.md:74-85`) | A hard budget, a timebox, and G0 before any market surface |
| P4 | Web3 gravity: the AMM, stable unit and staking become the reason people come | H | M | Roadmap energy flows to DeFi surfaces; users arrive for yield; privacy becomes a toggle | Market is support, not identity; no token; the stable unit gated at G4; measure where the work goes |
| P5 | No current: nobody runs nodes because nothing pays and nothing is rewarded | H | M | Peer count in single digits; nodes only on the founder's VPS | Grants and sponsored seeds, the desktop node by default, a published node-hours metric; never fake yield |
| P6 | The regulatory hook: the stable unit, AMM and asset issuance pull drypt into securities or money-transmission territory | M | H | The stable unit marketed as USD; a fiat ramp discussed; staking yield advertised | Keep the stable unit sandbox-only; counsel before G4; no token sale; no KYC inside |
| P7 | The legal vacuum: no entity can sign an auditor's contract or defend a mark | H | H | No auditor engaged; "owned by no one" with no steward | Decide a legal steward (a foundation is the standing question), extend the audit scope to the money path |
| P8 | Centralization in a decentralist costume: one producer set, configured keys, no slashing | M | H | Validators are local config; attestation keys are not chain-resolved | Chain-resolved validator set, stake of record, slashing after stake; publish the topology |
| P9 | Privacy leakage: the ledger becomes a chain-analysis dataset | M | H | Notes linked across blocks; peer IPs logged; the nullifier set is linear | I3, transport privacy, batching, no default logging |
| P10 | Post-quantum weight: ML-DSA-65 signatures are 3,309 bytes | M | M | Block and sync costs grow; attestation traffic hurts; mobile is impossible | A per-block budget (1 MiB decided), certificate trimming, batch verification, light clients |
| P11 | Honesty debt: the docs outrun the code and the manifest becomes a genre | H | M | A 64 KB handoff, open plan items, claims without evidence | `docs/claims.md`: a claim without evidence is removed, not softened; prune handoffs |
| P12 | Category confusion: investors call it web3, cryptographers smell quantum mysticism, nobody knows the user | H | M | "Quantum-native" copy; web3 framing; no named audience | `docs/positioning.md`: one sentence, one audience, a language rule, no "web4" |
| P13 | Supply chain: a RustCrypto dependency is compromised or broken | L | H | An advisory; unpinned or vendored drift | `Cargo.lock`, vendoring, advisory CI, reproducible builds |
| P14 | Founder bandwidth: the vision is wider than the hours | M | H | Branches and handoffs multiply; no gate closes | One gate at a time, narrow the next milestone, delegate |

## The three deaths that matter

- **Most likely (P4/P12)**: drypt is absorbed into web3's category and loses
  the thing that made it different. The defense is identity discipline, not
  more features.
- **Most existential (P3)**: without proofs it is not money. The defense is a
  budget and a gate.
- **Most avoidable (P2)**: the finality machinery exists and the docs already
  disagree; wiring it is bounded work.
