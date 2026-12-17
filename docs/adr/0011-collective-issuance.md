# ADR 0011: Collective issuance (a policy, a cap, a rule)

- Status: accepted for the policy quorum, the supply cap and the per-mint
  limit; proposed for a height-based rate limit and for the portal's multi-key
  flow
- Gate: G0 for a cap checked against real supply (see the last decision)
- Related: ADR 0003 (value conservation), `docs/product-spec.md` (the issuance
  section), `docs/dryptographi-manifest.md` Articles 5, 7 and 14

## Context

An issued asset was minted by exactly one key: the descriptor held the BLAKE3
commitment of one ML-DSA-65 verifying key, a mint carried that key and one
signature, and a renunciation was the same shape. Nothing bounded the supply
but the issuer's restraint, and a single stolen seed was the whole asset.

The manifest's third invariant is that no single party can mint alone
(`docs/dryptographi-manifest.md`, Article 14). A one-key issuer is that
party. This ADR records the rule that removes it.

## Decision 1: the issuer is a policy, not a key

    Policy { keys: [IssuerKey], threshold: u8 }

Each member is a key commitment, the same 32-byte hash as before
(`drypt_asset::issuer_key`). The threshold is at least

    quorum(n) = 2n/3 + 1

the rule consensus finality already uses for its validator set
(`crates/drypt-consensus/src/finality.rs`). The two crates cannot depend on
each other (`consensus` → `ledger`, and `asset` is below both), so the rule is
defined in each and `drypt-cli` holds a test that the two definitions agree.

`Policy::with_threshold` allows a stricter bar, never a weaker one: a monetary
policy may raise its requirement, not lower it. `MAX_POLICY_KEYS = 16` bounds
the record: every signer adds a 3.3 KiB ML-DSA-65 approval.

For four keys the threshold is three; for seven, five. One key is unchanged:
`Policy::single(key)`, threshold one.

## Decision 2: a mint carries approvals, each checked against the policy

    Approval { key: [u8], signature: [u8] }
    Mint { descriptor, asset, amount, commitment, approvals: [Approval] }

`Registry::apply_mint` checks, in order:

1. the descriptor derives the claimed asset id;
2. there are no more approvals than policy keys;
3. each approval's key is a member, no member appears twice, and each
   signature verifies over `(asset, amount, commitment)`;
4. the distinct valid approvals reach the threshold;
5. the amount is non-zero, the commitment is new, and the asset is not
   renounced.

A `Renounce` carries the same approvals over `(asset)`. Order is checked
before the expensive signature: membership and duplication are cheap hashes,
so a hostile record cannot buy thousands of ML-DSA verifications with one
block.

Approvals are sorted by key commitment and the codec requires strictly
increasing order, so a record has exactly one encoding.

## Decision 3: the cap and the rule are part of the asset's identity

    Descriptor { name, symbol, decimals, policy, cap: Option<u128>, rule }

- `cap` is the most the asset can ever mint. A mint that would exceed it is
  refused (`AssetError::CapExceeded`), and `Asset::remaining()` is what a UI
  can show.
- `IssuanceRule::PerMint { limit }` bounds one record, so a compromised
  quorum cannot take the whole cap in one block. `Open` leaves the cap as the
  only bound.

Both are inside the descriptor, so they are inside the asset id: a changed cap
is a new asset, never a quiet edit. That is deliberate: an issuer cannot
announce a cap and later widen it under the same name.

The id derivation is unchanged (`H(domain || encode(descriptor))`); the
descriptor's encoding simply has more fields, so every existing asset id
changes once. This is a devnet, and the registry is rebuilt from the block
log, so the change is a re-genesis, not a migration.

## Decision 4: a mint can be the last one

A `final` flag on the mint record makes the mint and the renunciation one
block. Today an issuer mints, then renounces in a later block, and the supply
is open in between. One block closes it.

This is additive: the renunciation record still exists for an asset whose
mint ended without a final mint.

## Decision 5: what a cap does not prove yet

A cap is checked against the registry's `minted`, which counts public mint
amounts. The notes those mints back hide their amounts, so until the range
and conservation proof (ADR 0003, G0) ties a public mint amount to a hidden
note amount, the cap bounds what the registry was told, not what exists. The
UI must not call a capped asset "provably scarce" before that.

## Consequences

- One stolen seed mints nothing: an attacker needs the threshold.
- The quorum is a trust assumption, not a proof: `t` colluding members can
  still mint up to the cap. The honest statement is "no single party", not
  "no party".
- Mint records grow by roughly `(t-1) × 3.3 KiB`. That is a block budget
  decision, not a cryptographic one.
- The portal registers and signs with one key by default (`Policy::single`);
  the sandbox and the wasm helpers already accept a policy, a threshold, a
  cap and several seeds.
- The native unit has no policy and keeps the devnet faucet.
