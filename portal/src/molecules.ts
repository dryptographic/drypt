/**
 * The molecular language: one image for each thing in the money.
 *
 * It is a narrative layer, never a rename. Every screen keeps its precise
 * word; Learn and the network view use the chemistry to make the cycle
 * legible, and always name the product term beside the image.
 */

export type Molecule = {
  /** The molecule that carries the meaning. */
  image: string;
  /** The product word it stands for. */
  term: string;
  /** One line, in the product's own terms. */
  line: string;
  /** The cycle stage it belongs to, when it has one. */
  phase?: string;
};

export const MOLECULES: Molecule[] = [
  {
    image: "droplet",
    term: "note",
    line: "one sealed unit of money: its ciphertext is the funds.",
    phase: "stream",
  },
  {
    image: "condensation nucleus",
    term: "issuer",
    line: "the key that seeds a coin and signs each mint.",
    phase: "rain",
  },
  {
    image: "solute",
    term: "asset",
    line: "a coin dissolved in the water: a name, a ticker, decimals.",
    phase: "rain",
  },
  {
    image: "basin",
    term: "ledger",
    line: "where commitments settle and nullifiers are spent.",
    phase: "basin",
  },
  {
    image: "cloud",
    term: "mempool",
    line: "blocks waiting to fall.",
    phase: "basin",
  },
  {
    image: "well",
    term: "node",
    line: "the well: it stores the water and cannot drink it.",
    phase: "basin",
  },
  {
    image: "estuary",
    term: "market",
    line: "coins meet, and a price is an observation on the waterline.",
    phase: "estuary",
  },
  {
    image: "freeze",
    term: "stake",
    line: "a note held still so a fee can settle on it.",
    phase: "estuary",
  },
  {
    image: "aquifer",
    term: "stability pool",
    line: "the deep reserve that absorbs a bad liquidation.",
    phase: "tide",
  },
  {
    image: "tide",
    term: "stable unit",
    line: "a unit that aims to hold while the water moves.",
    phase: "tide",
  },
  {
    image: "spring",
    term: "wallet",
    line: "your keys: the source everything else is drawn from.",
    phase: "spring",
  },
];

/** One line for each phase of the network view's descent. */
export const PHASE_NOTES: Record<string, string> = {
  vapour: "issuance rises: a coin's name and supply enter the air",
  precipitation: "a mint falls: a note is sealed to its owner",
  seep: "the market filters: coins meet in pools",
  aquifer: "the ledger stores: commitments in, nullifiers out",
  spring: "the wallet draws: your keys open what is yours",
};

/** The note for a phase, or an empty string for an unknown one. */
export function phaseNote(phase: string): string {
  return PHASE_NOTES[phase] ?? "";
}
