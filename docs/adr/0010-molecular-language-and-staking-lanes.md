# ADR 0010: The water cycle as narrative, and staking per asset

- Status: accepted for the language, the Learn page, the staking lanes and the
  portal navigation; proposed for protocol-level staking
- Gate: none claimed; a stake is still a sandbox custody, not a proven ledger
  object
- Related: ADR 0003 (value conservation), ADR 0008 (the fee split and stake
  custody), `docs/dryptographi-manifest.md`, `docs/holder-rewards.md`

## Context

drypt already speaks in water: the droplet mark, the dryp wave, the
dryptographi manifesto's cycle of phrase, note, ledger, mint, market and
stable. The staking card, meanwhile, could only ever stake one asset: the
sandbox held a single `StakeCustody`, so a holder with notes in three coins
had one lane and no way to name another. And the portal's router had no
memory: switching screens kept the old scroll position, and nothing could
travel back to where you were.

This ADR records the pass that fixed all three.

## Decision 1: the molecule is a narrative layer, never a rename

Every screen keeps its precise word (note, asset, issuer, ledger, node,
market, stake, stability pool, stable unit). Learn and the network view may
say the chemistry beside it, and always name the product term first. The
table lives in `portal/src/molecules.ts`; the cycle's five phases are
vapour (issuance), precipitation (a mint), seep (the market), aquifer (the
ledger) and spring (your wallet).

"drypt DNA" is said once, in the Learn hero: the metaphor in use is water,
and leaning molecular rather than literal keeps it honest. A glossary entry
that renamed a thing would be a lie about the system; an image that explains
it is not.

## Decision 2: the network view is always open

`portal/src/droplet.ts` no longer has a toggler or a `setExpanded` state. The
Home hero is the cycle: one drop falls through the five labelled strata,
leaving H2O triplets that condense onto the three registry rings, while mist
rises from the spring back to the vapour. A new block starts an extra drop.
The canvas caps device pixel ratio at 2, pauses while the window is hidden,
and yields to a labelled static SVG under `prefers-reduced-motion`. A
`drypt:block` pulse is the only event; there is no hidden state to close.

The onboarding hero keeps the calm caustic mark through
`mountDroplet(host, { expandable: false })`.

## Decision 3: the Learn page is the reference, beside Settings

The welcome page was hidden from the rail; its long-form content is the best
reference the product has. It is now `portal/src/screens/learn.ts` (route
`#/learn`, alias `#/welcome`), listed in the System group next to Settings and
linked from Help and from Settings itself. It carries the molecular primer,
the cycle, the three-pool comparison, the payout math, a first sip, the node
and custody guides, and the whole shared glossary, with an in-page index.

## Decision 4: staking is per asset, and a note stakes once

`StakeSandbox` is now `{ lanes: BTreeMap<AssetId, StakeLane>, height }`, one
lane per asset, each with its own custody and note serial. A request names its
lane with `asset` (64 hex, default the native unit); `claim` and `unstake`
also take `id`. The selected lane keeps the card's old JSON shape, and a new
`lanes` index lists every lane.

A stake may freeze a real held note: the request may carry the note's
`commitment` and `nullifier`, and the sandbox dedupes by nullifier across
lanes (each lane's custody has its own map, so the check spans them). The
wallet marks a staked commitment frozen and never offers it to Send, in the
`stakes` custody slot (`drypt.stakes.v1`).

What this is not: the node still does not move the note. The reward lane is
real accounting, but the stake is a sandbox custody, and the card says so.
Protocol-level staking needs the spend-authorisation and conservation proofs
(ADR 0003), a ledger section for stake state with replay and finality, and
wallet builders in wasm; it is gated behind them, not behind this UI.

## Decision 5: navigation remembers where you were

`portal/src/navigation.ts` keeps capped in-memory back and forward stacks. A
link click opens at the top and discards the forward branch; back and forward
(swipe, ⌘[ / ⌘], or the browser's own button) restore the scroll position you
left. The URL stays shareable: in-app moves use `history.replaceState`, so the
browser's history keeps meaning what it did.

Swiping is `portal/src/swipe-nav.ts`: horizontal wheel deltas accumulate to a
commit threshold, a cooldown swallows the momentum tail, horizontal scrollers
keep their gesture, and an edge touch drag reports progress. A 2px sliver
(`portal/src/swipe-indicator.ts`) shows the direction; it never joins the
layout and is hidden from assistive technology.

## Consequences

- The portal's tests cover the navigation model and the gesture without a
  browser (`tests/navigation.test.ts`, `tests/swipe-nav.test.ts`), and the
  Learn page's completeness (`tests/learn.test.ts`).
- The sandbox fixture is regenerated from the Rust handlers; the portal's
  decoders read `asset` and `lanes`.
- Deferred: a real protocol stake (spend proofs, ledger state, wasm builders),
  and partial staking of one note, which needs a change commitment the wallet
  has no proof for yet.
