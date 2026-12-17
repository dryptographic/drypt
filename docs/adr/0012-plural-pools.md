# ADR 0012: Plural pools (a pair, a venue)

- Status: accepted for the pool key, the program-per-venue derivation and
  virtual reserves; proposed for minted pools as chain state
- Gate: G0 for the swap proof, as ADR 0006 already says
- Related: ADR 0006 (minted pools), ADR 0008 (the fee split),
  `docs/dryptographi-manifest.md` Article 2

## Context

A pool was keyed by its canonical asset pair alone: `BTreeMap<Pair, Amm>`. So
one pair had exactly one reserve set, one price, and, in the minted custody
model, one program that owned all of its notes. "No single source of
liquidity" was false by construction: there was exactly one source.

## Decision 1: the key is the pair and the venue

    PoolKey { pair: Pair, venue: AssetId }

`venue` is a 32-byte namespace, all zeros for a pair's original pool. Every
`Pools` method takes a `PoolKey`, `list()` yields `(&PoolKey, &Amm)` in key
order (pair, then venue), and the exchange keeps them fully separate: a swap at
one venue leaves the other's reserves untouched, which the crate tests.

The `/amm` sandbox accepts an optional `venue` (hex, default zeros) on every
action and renders it in the pool state, so the portal can name a venue.

## Decision 2: a venue is a program, not a shared owner

`Program` (the owner of a minted pool's notes) commits to the pair, the venue
and the rule version:

    program_id = H("drypt/amm/program/v0" || a || b || venue || rule)

So the same pair at two venues has two owner tags, two nullifier keys and two
`rho` sequences: the notes of one pool can never be spent as the notes of
another, and the "ownerless by rule" property of ADR 0006 holds per venue
rather than per pair. `MintedPool::open_at(pair, venue, a, b)` is the
constructor; `open` is the original venue.

## Decision 3: what this does not fix

- **Virtual reserves: implemented.** ADR 0006 left open whether a minted
  pool starts from a donated seed or from a virtual reserve (`b = 0`, virtual
  `v`, sells capped at the real `b`). Both exist now. `Amm::open_with_virtual`
  prices against `reserve + virtual`, caps every payout at the real reserve
  so no phantom B ever leaves, and refuses LP operations because such a pool
  has no shares. `MintedPool::bootstrap_at` opens custody on that curve: the
  notes are the real reserves, the depth only prices, and `replay` still
  requires the notes to add up exactly. The `/amm` sandbox has a `bootstrap`
  action and the pool view reports the depth separately. What remains open is
  policy, not mechanism: which bootstrap a given pool uses, and the swap
  proof (G0).
- **Minted pools as chain state.** The `/amm` pools are sandbox state,
  journaled, not consensus state. ADR 0006's consequence stands: a minted
  pool needs a block section, a root, replay and an RPC surface before it is
  chain state.
- **Venue discovery.** A client learns venues from the node's state; there is
  no on-chain index yet.

## Consequences

- One pair can have many pools, each with its own reserves, price and program.
- Existing journals replay into the zero venue, so a data directory keeps
  working: `PoolKey::sole(pair)` is what an old entry means.
- The portal prefers the zero venue when it shows one pool per pair, and lists
  every venue as its own row.
