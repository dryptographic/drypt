# The dryp wave

_A mark, not a candle: what drypt can honestly draw about money it cannot see._

## Why not candles

A candlestick encodes open, high, low and close over a time bucket. That shape
assumes two things drypt does not have: a public price for the thing being
tracked, and a clock in the data. Shielded notes hide their amounts, and a
block header carries no timestamp at all (`Header` in `crates/drypt-ledger`).
Drawing a candle anyway would be decoration implying data - the manifest's
anti-pattern (Article 12).

## What a mark is

One dryp mark is one observation:

| Field | Meaning |
| --- | --- |
| `at` | When the node first saw the block, Unix ms. Node metadata, never consensus. |
| `value` | Where the series sat: a supply total, a pool price, a running net. |
| `weight` | How much activity the observation carried (notes + nullifiers). |
| `exact` | The exact value as a string when the geometry needs a lossy number. |

The marks are droplets on a **waterline**: the line connects observations in
time order, and the droplet's size is its weight. There is no body, no wick,
and no bucket that aggregates away the individual blocks.

## Where time comes from

`BlockHead.observed_at` is recorded by the node when it appends a block to
`blocks.log` (`<unix_ms> <hex block>`). It is metadata beside the block, not in
it: the block id never commits to it, a replay reproduces the same chain with
or without it, and a legacy log line (bare hex) simply has no time. An untimed
block is never placed at a guessed time - it is dropped from a timed wave.

This is why a wave can start empty on an old data directory and fill as new
blocks arrive. It is also why the axis says UTC and the summary says
"observed": the graph is what this node saw, not a consensus history.

## The layers

Five switchable layers over the same market screen:

- **Supply** - one waterline per minted asset, from the `series` RPC. The
  node re-derives each asset's minted total from the block log; the genesis
  point is zero at the first block the node saw.
- **Pool price** - the native price of each pooled asset, recorded as the
  Market reads the pool sandbox. A repeated price is not a new mark.
- **Chain flow** - the running `notes - nullifiers`: the waterline rises when
  commitments outpace spends and falls when a spend reveals more than it
  creates.
- **Block activity** - `notes + nullifiers` per block, the raw weight.
- **Your flow** - the local activity ledger for the selected asset: a send
  pulls the running line down, a receive or mint lifts it.

## What it deliberately does not claim

- Not circulating supply: minted is what issuance authorised. Shielding hides
  where it went, so circulating needs a range proof or a public burn.
- Not a market price: a pool price is an observation of one pool, not a trade.
- Not history: a fresh node has no past. The wave starts when the node does.
- Not final: the chain has no finality yet, so a wave can follow a branch that
  the network later abandons.

## Implementation

- `portal/src/wave.ts` - the mark math and the SVG renderer.
- `portal/src/wave-data.ts` - the adapters (chain, supply, wallet, pool price)
  and the bounded price sample store.
- `portal/src/screens/trade.ts` - the observatory panel on Market.
- `crates/drypt-node` - observed-at in the log, `series` on the wire.

The time decision itself is [`docs/adr/0007-observed-time.md`](adr/0007-observed-time.md).
