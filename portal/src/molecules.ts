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
  /** The long form: what the thing actually is, for the primer's dialog. */
  depth: string;
  /** The cycle stage it belongs to, when it has one. */
  phase?: string;
};

export const MOLECULES: Molecule[] = [
  {
    image: "droplet",
    term: "note",
    line: "one sealed unit of money: its ciphertext is the funds.",
    depth:
      "A note is the only thing the chain ever holds: a commitment to an amount, an owner and a randomiser, sealed to a recipient's view and spend keys. The ciphertext is the money; the ledger keeps a hash of it and, once spent, a nullifier. Lose the ciphertext and no key recovers it.",
    phase: "stream",
  },
  {
    image: "condensation nucleus",
    term: "issuer",
    line: "the key that seeds a coin and signs each mint.",
    depth:
      "An issuer is an ML-DSA-65 key pair generated in the page. The node stores only the issuance policy of public key hashes; every mint carries approvals the node verifies against it. The seed never crosses the wire, and the mint is renounced at genesis, so the supply cannot grow afterwards.",
    phase: "rain",
  },
  {
    image: "solute",
    term: "asset",
    line: "a coin dissolved in the water: a name, a ticker, decimals.",
    depth:
      "An asset is a descriptor: name, ticker, decimals and issuance policy. Its 32-byte id is a hash anyone can recompute, so a coin cannot be renamed or re-decimated later. The native unit is the first entry; every other coin is issued into the same registry beside it.",
    phase: "rain",
  },
  {
    image: "basin",
    term: "ledger",
    line: "where commitments settle and nullifiers are spent.",
    depth:
      "The ledger is an append-only Merkle mountain range of commitments. A block adds commitments and removes nullifiers; nothing is ever edited in place. A node can verify inclusion and non-reuse without learning who owns what, and replaying the log rebuilds the whole state.",
    phase: "basin",
  },
  {
    image: "cloud",
    term: "mempool",
    line: "blocks waiting to fall.",
    depth:
      "A mempool is unapplied work: notes to insert, nullifiers to check, mints and renounces to validate. A producer orders it into the next block. A draft is the same assembly without applying it, so a wallet can inspect exactly what it is about to sign.",
    phase: "basin",
  },
  {
    image: "well",
    term: "node",
    line: "the well: it stores the water and cannot drink it.",
    depth:
      "A node stores the chain and answers the JSON contract: status, notes, assets, drafts and submissions. It holds the water but cannot drink it: it has no view or spend key for any note. Its data directory is the chain; back it up and it replays, torn tail and all.",
    phase: "basin",
  },
  {
    image: "estuary",
    term: "market",
    line: "coins meet, and a price is an observation on the waterline.",
    depth:
      "A market is a set of ownerless constant-product pools, one per canonical asset pair and venue. Reserves set the price; a swap pays 0.3%, part deepening the pool and part funding the stakers of the asset paid in. No order book, no counterparty, no owner.",
    phase: "estuary",
  },
  {
    image: "freeze",
    term: "stake",
    line: "a note held still so a fee can settle on it.",
    depth:
      "A stake freezes a note's amount against a reward account's index. The index only rises as fees arrive, so a claim is floor(amount × index / WAD) minus what was already settled. The principal thaws after the unbond, and the stake keeps earning while it waits.",
    phase: "estuary",
  },
  {
    image: "aquifer",
    term: "stability pool",
    line: "the deep reserve that absorbs a bad liquidation.",
    depth:
      "The stability pool holds the stable unit and absorbs undercollateralized vaults: it repays the debt and receives the seized collateral at a discount. Deposits can claim or withdraw at any time. The risk is a bad liquidation or a peg under stress, and the pool is paid for carrying it.",
    phase: "tide",
  },
  {
    image: "tide",
    term: "stable unit",
    line: "a unit that aims to hold while the water moves.",
    depth:
      "The stable unit is a collateralized debt: a vault locks collateral and mints the unit against it, under an initial and a maintenance margin. It aims at a dollar, and it is only as strong as the collateral and the liquidations behind it. Nothing here promises par.",
    phase: "tide",
  },
  {
    image: "spring",
    term: "wallet",
    line: "your keys: the source everything else is drawn from.",
    depth:
      "A wallet is a recovery phrase expanded into view and spend seeds in the page. The view key opens notes addressed to you; the spend key authorizes their nullifiers. The node sees neither, and the phrase is the only backup that restores them.",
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
