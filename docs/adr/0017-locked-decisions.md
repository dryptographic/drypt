# ADR 0017: The locked decisions of 2026-12-17

- Status: decided (2026-12-17)
- Gate: none claimed; this record binds the other ADRs, it adds no mechanism
- Related: every ADR it names

## Context

A decision session walked the ADR set in order and locked one answer per open
question. This record is the log, so a later session reads the answer without
replaying the conversation.

## Decision

In ADR order:

| # | ADR | Question | Locked answer |
| --- | --- | --- | --- |
| 1 | 0001 | Primitive choices | Confirmed as-is (BLAKE3, ML-KEM-768, ML-DSA-65). |
| 2 | 0002 | Proof system | Plonky3 with post-quantum FRI; the `drypt-research` prototype stays the executable spec. Status now accepted. |
| 3 | 0003 | Value conservation | Accepted as written. Status now accepted. |
| 4 | 0004 | Consensus | The committed PoA validator set now; stake-weighted only after a post-quantum VRF decision. Status now accepted. |
| 5 | 0005 | USD rail | USD is a unit of account only: any registered asset can back a vault at the quorum price in force, and no fiat is imported. This supersedes the staged USDC import in the original text. |
| 6 | 0006 | Minted pools | Locked: one canonical pair per asset, virtual reserves, plural venues. |
| 7 | 0007 | Observed time | Confirmed as-is (node metadata, never consensus). |
| 8 | 0008 | Fee split and staking | Keep 25+5 bps and the 32/720 block constants; add fixed stake denominations; tune after the first devnet. |
| 9 | 0009 | No protocol mint fee | Confirmed as-is. |
| 10 | 0010 | Molecular language | Confirmed: narrative layer, never a rename. |
| 11 | 0011 | Collective issuance | Confirmed as implemented (policy quorum, cap, per-mint limit, final mint). |
| 12 | 0012 | Plural pools | Confirmed as implemented (pool key, program per venue, virtual reserves). |
| 13 | 0013 | Quorum prices | Median quorum, at least 3 feeders, 5-minute freshness, slashing later. |
| 14 | 0014 | Parameter governance | Policy quorum plus a 720-block timelock; emergency changes need a supermajority. |
| 15 | 0015 | The commons | O0-O5 as written; the genesis ceremony runs next. |
| 16 | 0016 | Margin model | Initial and maintenance margin named explicitly, a read-only margin view, tiers deferred. |

## Consequences

- Every ADR now has a locked answer; none is left "proposed".
- The answers that still need a mechanism are named, not hidden: the
  post-quantum VRF construction (blocks stake-weighting), the feeder
  slashing policy, and the genesis ceremony.

## Alternatives considered

- **Locking each answer in its own ADR only.** Rejected: a later session
  would have to diff fifteen files to reconstruct the session's outcome.
