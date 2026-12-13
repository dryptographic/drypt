# ADR 0006 - Minted pools, the genesis split and note custody

- Status: accepted for the custody model and the economics; the swap circuit
  remains proposed under G0
- Gate: G0 for the swap proof; nothing here claims it
- Related: ADR 0002 (proof system), ADR 0003 (value conservation),
  `docs/dryptographic-manifest.md` Articles 2, 6, 7 and 14

## Context

The end state this ADR designs for: **a minted coin's supply is held by no one,
and only pieces are purchasable.** Today a mint gives the creator the opening
supply and burns the authority (`TODO.md`, 2026-12-13); the AMM is ownerless
accounting with plaintext `u128` reserves and LP shares
(`crates/drypt-amm/src/lib.rs`); notes always name an owner derived from two
KEM shared secrets (`crates/drypt-note/src/lib.rs`).

Three constraints shape every choice:

1. **A note names an owner.** `owner = H(otpk)` and `otpk` comes from secrets
   only the recipient can recover. A note with no owner has no spender.
2. **A note amount is a `u64`.** A WAD reserve is a `u128`, so a reserve is
   necessarily several notes.
3. **There is no production proof system.** ADR 0002 is proposed; the only
   working prototype is the range and conservation STARK in
   `crates/drypt-research` (93 KiB, 18.9 ms prove, 1.2 ms verify).

## Decision 1 - the pool is a program, not a key holder

A minted pool is a **program**: `(canonical pair, rule version)`. Its notes
carry

- `owner = H("drypt/amm/program-owner" || program_id)`, and
- `rho = H("drypt/amm/pool-rho" || program_id || side || serial)`, with
- `nullifier_key = H("drypt/amm/program-nullifier-key" || program_id)`.

Both the owner tag and the nullifier key are **public by design**. That is the
whole idea: a pool note is not owned by a secret, it is owned by a rule, and
the node checks the rule. The nullifier is a double-spend tag, not a
capability - knowing it authorises nothing on its own.

Pool notes are therefore ordinary public notes with no KEM envelope. The
opening `(amount, owner, rho, asset)` is derivable from pool state, so anyone
can recompute the commitment and the nullifier.

Implemented in `crates/drypt-amm/src/custody.rs`: `Program`, `PoolNote`,
`Reserve`, `MintedPool`, `SwapNotes`, `MintedPool::replay`.

**The honest boundary.** Without the circuit, a node that validates the
transition is the trust anchor. That is not worse than the ledger today - it
inserts every submitted nullifier without proving ownership (manifest Article
7) - but it is *ownerless by rule*, not yet *ownerless by proof*. This ADR does
not claim the latter.

## Decision 2 - the genesis split

At asset creation the issuer mints the **entire supply** to the pool's first
note:

```rust
let genesis = PoolNote { side, serial: 0, amount: supply, asset };
let mint = Mint::authorize(&seed, descriptor, supply, genesis.commitment(&program));
// the block carries `mint` and the note; the node's existing UnbackedMint
// rule already refuses a mint whose commitment is not in the same block.
// then Renounce, and the authority is gone for good.
```

No other note of that asset can ever exist: the mint authority is renounced
(`drypt-asset::apply_mint` refuses a renounced asset). The supply is conserved
by the pool's own accounting, and the only way a piece leaves is a swap.

The counterpart reserve has to exist for the constant product to be defined.
Two bootstraps:

- **Donated seed (v0, the one the custody model implements).** The issuer or a
  patron permanently gives some B to the pool. No shares are issued for it, so
  the donation buys no claim. The starting price is `seed_b / supply`, a policy
  choice by the issuer, not an oracle.
- **Virtual reserves (the alternative).** Start with `b = 0` and a virtual
  `v`, so the price is `(b + v)/a` and the first buy has a finite price
  without a donation. Sells must be capped at the real `b` or the pool would
  owe phantom B. It keeps the CPMM formula exact but adds a parameter and a
  cap; it is a follow-up, not v0.

## Decision 3 - the pool grows by fees, never by owners

A minted pool has **no LP shares**. There is deliberately no redemption path
for the minted supply: that is what makes "held by no one" operational rather
than rhetorical. Ordinary exchange pools keep their shares; minted pools are a
distinct kind.

What the pool does have is the fee. Every swap leaves `0.3%` behind, so

- `k = a * b` is monotone across every swap (the differential test holds it),
- depth grows with volume, forever, with no manager, and
- donations can deepen either side and buy no claim.

Price discovery is the curve itself: `price(A in B) = b / a`. Buying A lowers
`a` and raises `b`; selling A does the reverse. Traders are protected by
`min_out` (or `tolerance_bps`), never by an admin.

## The custody transition

Reserves are held as many `u64` notes. A debit spends the largest notes first
(fewest spends), returns a change note when a note is only partly used, and
hands back the spent notes with their nullifiers. A credit splits the amount
into `u64` chunks with fresh serials.

One swap produces a `SwapNotes` witness: the action `(side, amount_in,
min_out)`, the swap receipt, the spent notes with nullifiers, the created
notes, and the reserve movement. `advance` is the single implementation of the
rule: `MintedPool::swap` applies it, and `MintedPool::replay` re-derives it from
a prior state and refuses anything that differs. The node trusts nothing in the
witness beyond what the rule reproduces exactly.

## The invariant

For one swap, let the pool's notes before be the multisets `P_a`, `P_b` and
after be `P'_a`, `P'_b`, and let the trader contribute `t_in` and receive
`t_out`.

1. **Ownership** - every pool note has `owner = H(program)` and
   `rho = H(program || side || serial)`.
2. **Nullifiers** - every spent pool note reveals `nf = H(nullifier_key, rho)`;
   the spent set is exactly the debit set.
3. **Freshness** - every created note's serial is greater than any serial ever
   used for that side; no nullifier repeats.
4. **Range** - every amount is in `[0, 2^64)`.
5. **Conservation, per asset** - `sum(P) + t_in = sum(P') + t_out`.
6. **Curve** - `P'` is exactly the constant-product fill of `P` with the fee:
   `a' * b' >= a * b`, with the output bounded below by `min_out`.
7. **Bound** - `t_out >= min_out`.

Why these and not more: conservation keeps the pool from creating value;
ownership plus nullifiers make the notes the pool's and un-replayable; range
keeps the arithmetic honest; and the curve inequality is what makes the pool
solvent for every future swap, because `k` never decreases. Together they say:
*the pool can always pay its debts, and only the rule moves it.*

Today 1-7 are checked in plaintext by the node (devnet trust model). Later,
one circuit per spend proves 1-5 on committed values plus the curve relation 6,
and the ledger verifies it before inserting a nullifier (ADR 0003). The circuit
is the same statement the custody module already enforces, which is why the
module is the executable specification.

## The post-quantum budget

Pool notes carry no KEM envelope (they are public), so their on-chain cost is
a 32-byte commitment and a 32-byte nullifier each. The proof is the expensive
part: in the prototype, one spend is ~93 KiB and ~19 ms to prove. A swap
touches at least three spends (two pool notes and the trader's input) and two
outputs, so ~300 KiB and ~60 ms of client proving - inside the 4 MiB wire frame
(`crates/drypt-consensus/src/wire.rs`) but a serious block budget that must be
measured before minted pools become chain state. Plonky3 (ADR 0002) is expected
to shrink the proof; the note format does not change either way.

## Consequences

- Minted pools are consensus state, not sandbox state: they need a block
  section and a root like `mints`/`issuance_root`, replay, and an RPC surface.
  This ADR and the custody module are the model for that step; the sandbox
  `/amm` keeps serving ordinary exchange pools meanwhile.
- `u64` note amounts force multi-note reserves; debits are largest-first so a
  swap spends as few notes as possible.
- No shares means no claim-based liquidity: minted pools grow by fees and
  donations only. That is the price of "held by no one", paid deliberately.
- The genesis price comes from the seed ratio. An issuer who wants a different
  start donates a different seed - visible and permanent.
- Until G0, node validation is the trust anchor, exactly as it already is for
  every nullifier.

## Alternatives considered

- **A pool key held by the node operator.** Simple, but the operator can spend
  the supply: not ownerless even by rule. Rejected.
- **Threshold custody (t-of-n MPC among validators or LPs).** Hides the key, but
  adds key management and still needs a rule; no proof is gained. Rejected for
  now.
- **LP shares in the genesis pool.** Reintroduces an owner who can redeem the
  supply. Rejected: it defeats the point.
- **Public reserve accounting, notes only at the edges.** Smallest change, but
  the end state needs the pool to be a note holder, and it leaves the pool
  outside the note tree. Rejected as the end state (it is today's sandbox).
- **Mint the supply to a black hole.** Provably unspendable, but nothing is
  purchasable - it removes the market instead of making it ownerless. Rejected.
- **A fixed-price primary sale or an LBP bootstrap.** Workable, but the virtual
  reserve keeps the exact CPMM math and needs no auction machinery.

## Open questions

- Donated seed or virtual reserves for the genesis pool? v0 implements the
  former; the latter avoids the issuer setting a price.
- Should minted pool reserves be committed (private) from the first circuit, or
  stay public until the proof is audited?
- The AMM-as-chain-state shape: block section, `amm_root`, replay, and how a
  swap names its notes without bloating the block.
- LP share notes for ordinary exchange pools (a separate custody problem: a
  share is a claim on both reserves).
