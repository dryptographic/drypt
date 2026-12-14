# Prices and time

A dryp mark is one observation on a waterline: a value, a time, and the
weight of the thing that was observed. It replaces a candle because drypt
cannot honestly draw one. A candle needs a public open, high, low and close
for a fixed interval. drypt hides amounts, block headers carry no consensus
clock, and a pool price is a live reading of public reserves rather than a
recorded trade. So the market draws what is known - where the price sat when
someone observed it - and never invents the rest.

## Where a price comes from

Every price is an observation by a venue, and every observation keeps its
venue and its timestamp:

- **The pool.** The AMM's reserves are public sandbox state
  (`crates/drypt-cli/src/lib.rs:837`), so the spot price is exact 256-bit
  math over them. The portal samples it while the Market screen is open (on
  load, on every pool action, and every 30 seconds) and stores one mark per
  change in `localStorage`. The timestamp is when this browser read it.
- **A feed.** Any venue can publish `feeds/prices.json` beside the portal.
  A quote carries the asset, the unit it is priced in, a decimal price, the
  time the venue says it observed it, and a source label. The decoder is
  strict: an unknown field, a float literal, a malformed id or a negative
  time rejects the whole document rather than half-reading it.
- **Signed quotes (next).** ML-DSA-65 already exists in `drypt-crypto`, and
  the wasm crate already signs receive cards, mint records and marks. A
  signed quote binds the fields above to a verifying key, so the market can
  show "signed by this venue" instead of "claimed by this venue". Until then
  a feed is a claim, not a proof, and the UI says so.

## The feed format

```json
{
  "version": 1,
  "quotes": [
    {
      "asset": "abababababababababababababababababababababababababababababababab",
      "quote": "0000000000000000000000000000000000000000000000000000000000000000",
      "price": "2.5",
      "at": 1766000000000,
      "source": "acme-oracle"
    }
  ]
}
```

- `asset`: the 64-hex asset id.
- `quote`: the unit the price is in - a 64-hex asset id (the zero id is the
  native DRYPT unit) or a short token such as `USD`.
- `price`: a non-negative decimal **string**. A JSON float would already
  have lost precision before the decoder saw it.
- `at`: Unix milliseconds, as the venue observed it.
- `source`: a non-empty label, at most 64 characters.

Quotes are grouped by `(asset, quote)`, so a DRYPT price and a USD price of
the same asset never share one waterline. An absent feed is silence; a feed
that is present and unreadable is reported in the Market.

## Time

There are three clocks, and the UI never conflates them:

- **Arrival time** (`observed_at`): when this node first saw a block. It is
  node metadata, not consensus - the header has no clock and the block id
  never commits to it. Legacy blocks stored before arrival times are dropped
  from timed waves, never placed at a guessed time.
- **Venue time**: the `at` a price feed claims for its quote.
- **Read time**: when the portal sampled the pool.

The wave axis is UTC and every mark's tooltip carries its own time.

## Trust model

A price is only as public as its venue. The pool price is verifiable by
anyone reading the same reserves. A feed quote is a claim by its `source`
until quotes are signed, and even a signed quote is only as trustworthy as
the key you choose to trust - the market shows the source, not a verdict.
