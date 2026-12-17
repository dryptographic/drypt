# ADR 0013: Quorum prices (a signed quote, a median, a freshness window)

- Status: accepted for the quote format, the quorum rule and the vault
  boundary; proposed for signing quotes in the page and for a feeder set as
  chain state
- Gate: none claimed; a signed quote is a claim by a known key, not a fact
- Related: ADR 0007 (observed time), `docs/prices.md`,
  `docs/dryptographi-manifest.md` Articles 6 and 14

## Context

Every price in the product was a claim: the AMM's spot price is exact over
public reserves, but a feed quote was a JSON number with a `source` label and
nothing binding it to that source. `docs/prices.md` said so: "a feed is a
claim, not a proof, and the UI says so". The stable engine took a raw `u128`
from its caller, so a liquidation could run on a number anyone could assert.

ML-DSA-65 was already in `drypt-crypto` and the wasm crate already signed mint
records and marks. What was missing was a rule for *whose* signatures count
and *how* they combine.

## Decision 1: a quote is a signed observation

    Quote { asset, quote_asset, price: u128, at: u64, key, signature }

`price` is WAD, `at` is Unix milliseconds as the feeder observed it, and the
feeder is named by the commitment of `key`
(`H("drypt/oracle/feeder/v0" || key)`) so a policy never carries a 2 KiB key.

The signed message is fixed-width and domain-separated:

    "drypt/oracle/quote/v0" || asset || quote_asset || price(16 LE) || at(8 LE)

A quote is self-contained: any verifier can check it without a key lookup, and
a quote cannot be moved to another pair, price or time.

## Decision 2: the quorum is the same policy rule, and the answer is the median

    Quorum { policy: Policy, max_age_ms, max_spread_bps }

`Policy` is `drypt-asset`'s: the same t-of-n key set and two-thirds floor an
asset's issuance uses. `Quorum::price(quotes, asset, quote_asset, now)`:

1. quotes for another pair are ignored (a caller may hold a whole feed);
2. each quote for this pair must be from a policy member, from a feeder not
   already counted, validly signed, not from the future (`at <= now`) and not
   older than `max_age_ms`;
3. the distinct feeders must reach the policy threshold;
4. the answer is the **median** price (the lower median for an even count),
   never a mean: one liar cannot drag it;
5. the spread between the lowest and highest accepted price must be within
   `max_spread_bps` of the median, checked exactly as
   `spread <= price * bps / 10_000` with checked arithmetic, so a price too
   large to check is refused instead of rounded into acceptance;
6. the median must be non-zero.

The proof keeps the feeders and the oldest accepted `at`: a proof is no
fresher than its stalest input.

A bad quote for the requested pair refuses the whole proof; it is never
silently dropped. Silence is a missing quote, not an invalid one.

## Decision 2b: what `now` is

`now` is Unix milliseconds from the node's clock, passed in by the caller.
This is a boundary, not consensus: a block header carries no clock (ADR 0007),
and a price is not chain state. The freshness window is what limits replay of
an old signature.

## Decision 3: the engine stays price-agnostic; the boundary verifies

The stable engine (`drypt-stable`) is a pure accounting machine: it takes a
price and bounds it by its own `max_price`, and it knows nothing about who said
the price. Coupling it to `drypt-oracle` would make the accounting engine
depend on a signature format for no accounting gain.

So the proof is checked where the price enters:

- `drypt serve --price-policy KEY[,KEY...]` (with `--price-max-age-ms` and
  `--price-max-spread-bps`) configures a feeder quorum;
- with one configured, `/vault` refuses a raw `price` and requires
  `price_quotes` (the pair is `asset`/`price_asset`, both defaulting to the
  native unit);
- the vault state reports `price_source`: `{"kind":"caller"}` or
  `{"kind":"quorum","feeders":n,"at":ms}`;
- the engine's `max_price` remains as the outer bound, unchanged.

Without a policy the raw price is still accepted, and the state says
`caller`: that is the devnet path, and it is labelled rather than hidden.

## Decision 4: what a signed quote still is not

A quorum of liars is a louder claim. Signing proves *who* said a price, not
that it is true: a feeder can be wrong, stale within the window, or captured.
The proof removes the single anonymous source, nothing more. Slashing a bad
feeder needs stake, which is not chain state yet (ADR 0008).

## Consequences

- A price can no longer be changed by someone who merely controls the request:
  they must control the threshold of the feeder set.
- The portal's static feed (`portal/src/prices.ts`) is unchanged: verifying
  signed quotes in the page needs the wasm bundle on the Market screen, which
  is a follow-up. The vault path is where the money moves, and it is covered.
- Quote records are large (3.3 KiB each); a proof of a 3-of-4 policy is ~10 KiB
  of request body, which the HTTP surface's size bound already covers.
