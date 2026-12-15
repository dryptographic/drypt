/**
 * Plain definitions for the words the portal uses, shared by the Help menu
 * and the "What is this?" notes on each screen.
 */

export type GlossaryEntry = { term: string; definition: string };

export const GLOSSARY: GlossaryEntry[] = [
  {
    term: "drypt",
    definition:
      "Private digital cash for the post-quantum era: one local node serves a ledger of sealed notes, a coin registry, trading pools and a stable unit.",
  },
  {
    term: "note",
    definition:
      "The unit of money. A note is a locked parcel addressed to your two keys; the sealed note is the funds, and only its holder can open it.",
  },
  {
    term: "commitment",
    definition:
      "A hash of a note, and all the chain stores. It hides the amount and owner while still binding them: a note can only ever open to its one commitment.",
  },
  {
    term: "nullifier",
    definition:
      "A value derived from a spent note. Publishing it proves the note was spent exactly once, without revealing which commitment it came from.",
  },
  {
    term: "asset",
    definition:
      "A coin in the registry: a 32-byte id anyone can recompute, a name, a ticker, decimals, and optionally an issuer. The native unit is the first entry.",
  },
  {
    term: "handle",
    definition:
      "An @name for a receiving address, claimed with a signature from your wallet and unique on this node. Search it on the Market page to find someone.",
  },
  {
    term: "decimals",
    definition:
      "How many base units make one whole coin: at 6 decimals, one coin is 1,000,000 units. The ledger stores integers only, and the count is fixed when the coin is minted, so it is part of the asset id.",
  },
  {
    term: "mint mark",
    definition:
      "A coin's official logo, sealed to its asset id and signed by its issuer, shown inside a scannable QR that opens the coin's link.",
  },
  {
    term: "issuer",
    definition:
      "The ML-DSA-65 signing key allowed to mint a coin and publish its mark. The node knows only a hash of the public key; the secret seed stays with whoever created the coin.",
  },
  {
    term: "pool",
    definition:
      "A constant-product exchange per canonical asset pair: reserves on both sides, 0.3% to liquidity providers, and a slippage floor on every swap.",
  },
  {
    term: "vault",
    definition:
      "Your encrypted custody document: sealed notes, issuer seeds, handles and contacts, sealed with a key the node never sees. The header's lock drops the key; the unlock gate asks for it again.",
  },
  {
    term: "stable unit",
    definition:
      "The unit that aims to hold a dollar peg. It is backed by the stability pool, and the Stable screen exposes only the pool: deposit, claim and withdraw. No borrowing is offered.",
  },
  {
    term: "stability pool",
    definition:
      "Deposits of the stable unit that absorb a position falling under its minimum: the seized collateral divides pro rata among depositors, who can claim or withdraw at any time.",
  },
  {
    term: "ML-KEM",
    definition:
      "The NIST post-quantum key encapsulation mechanism (FIPS 203), built on module lattices. drypt uses it to seal notes to their recipient.",
  },
  {
    term: "ML-DSA",
    definition:
      "The NIST post-quantum signature scheme (FIPS 204), also module-lattice based. Issuer mints and the node's own records are signed with it.",
  },
];

/** The definition for a term, case-insensitively, or null when unknown. */
export function define(term: string): string | null {
  const wanted = term.trim().toLowerCase();
  return GLOSSARY.find((entry) => entry.term.toLowerCase() === wanted)?.definition ?? null;
}
