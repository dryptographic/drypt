# ADR 0015: The commons invariants (who can do what alone)

- Status: accepted as the checklist; the statuses are as of this record
- Gate: none claimed
- Related: ADR 0006 (minted pools), ADR 0011 (collective issuance),
  ADR 0013 (quorum prices), ADR 0014 (parameter governance), ADR 0004
  (consensus), `docs/dryptographi-manifest.md` Article 14

## Context

"No one person or entity owns the pool" is only a design if it is a
predicate someone can check. A currency has five things that can be owned:
the power to issue it, to hold it, to validate its history, to price it, and
to change its rules. This ADR writes the invariant for each, and states
honestly which hold today.

## The invariants

**O0. No single act defines the chain.** Genesis is a ceremony, not a key.
*Not holding.* `chain_id` is `H(domain || name)` and the first block is
whoever starts the node first. Mitigation: publish the genesis digest, run a
ceremony, pin the chain id out of band. Nothing in the code enforces it yet.

**O1. No single key can mint, or stop a mint.** *Partly holding.* A
descriptor now commits to a policy and a mint needs its threshold
(ADR 0011), and an asset can carry a supply cap and a per-mint limit. What is
left: the portal's default flow registers a one-key policy, and a cap cannot
yet be checked against real supply (G0). A quorum can still collude: the
honest statement is "no single party", not "no party".

**O2. No key can move a pool's reserves; only the replayed rule can.**
*Holding by rule.* A minted pool's notes are owned by a program derived from
`(pair, venue, rule)`, its owner tag and nullifier key are public hashes of
that id, and `MintedPool::replay` re-derives every transition the node is
shown (ADR 0006). Without the swap circuit the node validating the rule is the
trust anchor: *ownerless by rule, not yet by proof*.

**O3. No single validator can finalize a block.** *Partly holding.* A
certificate needs a strict two-thirds quorum, it names the validator set it
was made under, a block header commits to that set (`validators_root`) and
every change to it is a block's `validator_changes`, replayed by the ledger.
`drypt-consensus` finalizes a certified block (`Chain::finalize`) and fork
choice then refuses any branch that does not descend from it; the node tracks
attestations locally and persists the finalized head. What is left: attestations
are not exchanged over the peer wire, the node's configured producer set is a
local policy alongside the chain's set, the attestation keys are configured
rather than resolved from chain state, and slashing an equivocating validator
needs stake, which is not chain state.

**O4. No single source sets a price the money path trusts.** *Partly holding.*
`drypt-oracle` combines signed quotes from a policy quorum: distinct feeders,
freshness, spread, median. `/vault` refuses a raw price once a feeder policy is
configured and reports where its price came from. What is left: without a
policy the raw price is still accepted (labelled `caller`), and the portal's
static feed is unsigned.

**O5. No single party can change a parameter or an invariant.** *Partly
holding.* `drypt-governance` implements the signed proposal, the policy
quorum, the timelock and the activation height, and invariant changes are
meant to use a near-unanimous policy. What is left: the registry is not chain
state, no engine reads it, and no portal view shows it. `GOVERNANCE.md`'s
promise is a process commitment until then.

## The one table

| id | invariant | status | what would make it hold |
| --- | --- | --- | --- |
| O0 | no single act defines the chain | not holding | a published genesis ceremony |
| O1 | no single key mints | partly | policy by default in the portal; cap under G0 |
| O2 | only the rule moves a pool | holding by rule | the swap circuit (G0) |
| O3 | no single validator finalizes | partly | chain-resolved keys; stake for slashing |
| O4 | no single price source | partly | policy required, no raw path; signed portal feed |
| O5 | no single party changes a rule | partly | governance as chain state and engine input |

## What a quorum is, and is not

Every "no sole owner" property converts one single point of trust into a
quorum assumption. A quorum of `n` with threshold `2n/3+1` assumes fewer than
a third are Byzantine. That is a real improvement, not magic: a larger quorum
costs more to capture, and no quorum is ownerless in the absolute sense.

The distinction to keep in the product's language: *no key* (the pool's
custody), *no single key* (issuance, prices, parameters), and *no single
validator* (finality). A UI that says "ownerless" for all three would be
rounding up.

## Consequences

- The README and the manifest report O0-O5 as holding or not, with no
  optimistic rounding.
- The metaphor is unaffected: a catchment, not a key, is what a spring is
  (ADR 0010 keeps the molecule as a narrative layer).
