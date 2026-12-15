# ADR 0009: A mint pays no protocol fee

- Status: decided (no protocol fee); the issuer-opt-in field is deferred
- Gate: none claimed; this is a policy on where value flows, not a proof
- Related: ADR 0003 (value conservation), ADR 0006 (minted pools),
  ADR 0008 (the swap fee split), `docs/holder-rewards.md`

## Context

The swap fee has an owner because a swap has a counterparty: the pool hands
over inventory and the 0.3% pays for it. A mint has no such counterparty. The
issuer signs a note with its own key and the node records it; no pooled
inventory moves. The question this ADR settles is whether a mint should also
credit the reward account that ADR 0008 created.

## Decision

No protocol-wide mint fee. The swap fee remains the only fee that feeds the
reward account.

1. **There is no service to compensate.** A mint consumes block space and
   verification, which the node meters as policy, not liquidity that a fee
   would restore.
2. **A fee in the minted asset is not yield.** It would pay stakers with units
   the issuer just created: a transfer from the issuer, inflatable at will,
   that values every staker's claim at the issuer's discretion.
3. **It would park for a stranger.** The reward account of a brand-new asset
   has no stakers, and ADR 0008 hands parked fees to the first staker: the
   first person to stake a fresh coin would take the whole first mint fee for
   nothing.
4. **It taxes creation and rewards incumbency**, the wrong shape for a
   registry that is meant to be open to new issuers.

## Alternatives considered

- **A protocol fee in the minted asset.** Rejected by 2 and 3 above.
- **A fee in the native unit.** Rejected: it prices a mint in another coin,
  needs an oracle or a fixed price, and breaks ADR 0008's rule that a fee paid
  in an asset rewards that asset's stakers.
- **An issuer-opt-in fee in a v2 asset descriptor**, credited to that asset's
  reward account. This is the only form that makes sense: the issuer decides,
  the descriptor makes it visible before anyone holds the coin, and only the
  issuer's own minted value moves. It needs descriptor v2 and is deferred.

## Consequences

- A mint stays free; a trade pays 30 bps; staking yield stays tied to trading
  volume, and the docs say so.
- An issuer keeps full discretion over its supply. The descriptor, not a
  protocol rake, is the only place a holder can see what an issuer committed
  to.
- If an issuer wants its coin's market to fund its holders, the path is the
  opt-in descriptor field, not a protocol-wide fee.
