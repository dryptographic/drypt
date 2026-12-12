/**
 * Plain definitions for the words the portal uses, shared by the Help menu
 * and the "What is this?" notes on each screen.
 */

export type GlossaryEntry = { term: string; definition: string };

export const GLOSSARY: GlossaryEntry[] = [
  {
    term: "drypt",
    definition:
      "A post-quantum monetary substrate: a ledger of commitments, a private note format, an asset registry, pools, and a stable unit, all served by one local node.",
  },
  {
    term: "note",
    definition:
      "The unit of money. A note is a ciphertext sealed to a recipient's view and spend keys; the sealed note is the funds, and only its holder can open it.",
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
      "A registry entry with a 32-byte id anyone can recompute, a symbol, decimals, and optionally an issuer. The native unit is the first entry.",
  },
  {
    term: "issuer",
    definition:
      "The ML-DSA-65 key allowed to mint an asset. The node knows only the commitment of its verifying key, and the seed stays with whoever holds the asset.",
  },
  {
    term: "pool",
    definition:
      "A constant-product exchange per canonical asset pair: reserves on both sides, 0.3% to liquidity providers, and a slippage floor on every swap.",
  },
  {
    term: "vault",
    definition:
      "The stable unit's engine: collateral is deposited, DRIP is minted against it, and the vault is liquidatable below 120% and redeemable at the peg.",
  },
  {
    term: "stable unit",
    definition:
      "DRIP, minted against collateral rather than issued. It targets a peg, is backed by the stability pool, and is the unit the vault screen exercises.",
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
