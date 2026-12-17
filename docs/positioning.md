# Positioning

Status: decided 2026-12-17. Every surface, README and pitch answers to this
document.

## One sentence

drypt is sovereign money for the personal web: post-quantum, private by
construction, and verifiable on a node you run.

## The category

It is not web3. Web3's unit is the token, its citizen is the wallet, and its
business is financializing attention. drypt's unit is the note, its citizen is
the node, and its constitution forbids the token sale, the KYC desk and the EVM
clone (`docs/dryptographi-manifest.md:136-148`).

When a label is required, drypt is a **post-quantum settlement substrate** (the
technical descriptor) and **the money layer of the personal web** (the product
claim). The money comes first; the wider web is what it can grow into, not what
it promises today.

Never use "web4": a category with no definition borrows credibility it cannot
return.

## The four nouns

| question | web3 | drypt |
|---|---|---|
| what is value? | a token balance | a private note: commitment + nullifier |
| who holds it? | a wallet | a node the user runs |
| who decides? | token governance | the holder's custody, plus an asset's issuance policy |
| what is issued? | tokens | assets with a named policy and supply cap |

## Market is support, not identity

The AMM, the stable unit and staking exist because an economy needs them
(`README.md:47-63`), not because they are the point. The stable unit stays
sandboxed until G4. No tradable token exists, ever (decision 2026-12-17). If the
market becomes the reason people come, drypt has become a DeFi L1 with a water
theme.

## Language rules

- **Quantum**: "post-quantum" only. The primitives are classical ML-KEM-768,
  ML-DSA-65 and BLAKE3 (`docs/dryptographi-manifest.md:35-50`); the network is
  built to survive a quantum adversary, it does not "think like quantum". Never
  "quantum-native", and never "quantum-proof" without naming the assumption.
- **Molecules**: the molecular image sits beside the product term ("a node (a
  molecule)"), never instead of it (`docs/adr/0010-molecular-language-and-staking-lanes.md:22-34`).
- **Honesty**: a claim lives in `docs/claims.md` only with evidence. A claim
  without evidence is removed, not softened. No trust-me adjectives.

## The audience

The first citizen is the privacy-holding self-custodian: someone who already
understands that custody is verification, and is willing to run a desktop node
to keep it (decision 2026-12-17).

## The wedge

Public claim: **run your own node**. Technical claim: **post-quantum private
money**. The wedge is a verb the reader can do today; the technical claim is
why it matters.

## What would falsify this

If users arrive for the market, if the node becomes optional in the product, or
if "quantum" returns to the copy as a claim rather than an assumption, this
document is wrong and should be rewritten, not reinterpreted.
