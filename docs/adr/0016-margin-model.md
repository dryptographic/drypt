# ADR 0016: Initial and maintenance margin

- Status: accepted (2026-12-17)
- Gate: none claimed; this is engine policy, not a proof
- Related: ADR 0014 (parameter governance), `crates/drypt-stable/src/lib.rs`

## Context

The stable engine has always had two ratios: `min_collateral_ratio`
(enforced after a mint or a withdrawal) and `liquidation_ratio` (the point
below which a vault can be liquidated), plus a flat `liquidation_penalty`.
They were named after their enforcement sites, not after what they mean, and
nothing let a holder ask "how close is this vault to liquidation?" without
re-deriving the arithmetic.

Tiered maintenance margin (a lower threshold for larger vaults) is a real
design in mature CDP systems, but it changes liquidation ordering and the
economics of the stability pool, and there is no devnet data yet to justify
a tier table.

## Decision

1. The two ratios are named for what they are: **initial margin**
   (`min_collateral_ratio`) and **maintenance margin**
   (`liquidation_ratio`). The governed parameter ids stay
   `stable.min_collateral_ratio` and `stable.liquidation_ratio`: a rename of
   a governed id is a governance event, and there is nothing wrong with the
   numbers to fix by renaming them.
2. The engine exposes a read-only **margin view**,
   `margin_ratio(owner, price) -> (ratio, Margin)`, with three states:
   `Healthy` (at or above initial), `Warning` (below initial, at or above
   maintenance), `Liquidatable` (below maintenance). It computes the same
   `collateral * price / debt` the engine enforces, so a UI cannot show a
   healthier number than the engine acts on, and it never mutates a vault.
3. **Tiered maintenance margin is deferred** until the first devnet produces
   real distribution data. If it lands it changes liquidation ordering, so
   it needs its own ADR and a governance parameter per tier.

## Consequences

- No wire change: the parameter names, ids and arithmetic are unchanged, and
  the view is an accessor. `cargo test -p drypt-stable` pins the boundary
  behaviour (150% is healthy, 120% is a warning, below is liquidatable).
- A wallet, the portal sandbox or an RPC surface can render vault health from
  one call instead of duplicating the ratio formula.
- The penalty stays flat for now; it is already governed.

## Alternatives considered

- **Tiered maintenance margin now.** Rejected for now: no data to set the
  tiers, and it reorders liquidation.
- **A single ratio.** Rejected: without a gap between initial and maintenance,
  a vault at the boundary oscillates between mintable and liquidatable.
