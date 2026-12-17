/**
 * The TypeScript mirror of the `/vault` and `/amm` sandboxes served by
 * `drypt serve` (crates/drypt-cli).
 *
 * These shapes are not `drypt-rpc`: they are the stable engine and the pool
 * rendered as JSON for the Vault and Trade screens. Like `wire.ts`, the mirror
 * carries strict decoders: every field is checked by name and type, and a
 * shape with an unknown, missing or mistyped field is rejected instead of
 * being half-read.
 */

import { exact, flag, list, malformed, nullable, object, text, wad, count } from "./json.ts";

export type VaultState = {
  vault: { collateral: string; debt: string } | null;
  ratio: string | null;
  pool: { stable: string; collateral: string };
  pool_share: { stable: string; collateral: string } | null;
  total_debt: string;
  total_collateral: string;
  price: string;
  /** Where the price came from: the caller's number, or a signed feeder quorum. */
  price_source: { kind: "caller" } | { kind: "quorum"; feeders: number; at: number };
  event: string | null;
  error: string | null;
};

export type VaultAction =
  | { action: "reset" | "open" | "liquidate" | "status" | "claim"; price?: string }
  | { action: "deposit" | "mint" | "redeem" | "stability" | "unstake"; amount: string; price?: string };

export type AmmPoolView = {
  /** The canonical pair: `a` sorts before `b`, and side `a` is `pair.a`. */
  pair: { a: string; b: string };
  /** The pool instance for this pair; all zeros is the pair's original pool. */
  venue: string;
  pool: { a: string; b: string; shares: string };
  /** Depth the curve prices against but no note backs. */
  virtual: { a: string; b: string };
  price: string | null;
};

export type AmmQuote = {
  amount_in: string;
  amount_out: string;
  fee: string;
  /** The part of `fee` that stays with liquidity providers. */
  lp_fee: string;
  /** The part of `fee` that funds stakers of the input asset. */
  reward_fee: string;
  price_impact: string;
};

export type AmmState = {
  pools: AmmPoolView[];
  quote: AmmQuote | null;
  event: string | null;
  error: string | null;
};

export type StakeView = {
  id: string;
  amount: string;
  stake_height: string;
  earning_since: string;
  unlock_height: string;
  active: boolean;
  accrued: string;
};

export type StakingAccount = {
  staked: string;
  index: string;
  deposited: string;
  claimed: string;
};

export type StakingState = {
  /** The lane these account and stakes figures belong to. */
  asset: string;
  height: string;
  account: StakingAccount;
  stakes: StakeView[];
  /** Every asset with a lane, so the picker lists coins in one round-trip. */
  lanes: StakeLaneView[];
  event: string | null;
  error: string | null;
};

/** One asset's staking lane: its reward account and open stakes. */
export type StakeLaneView = {
  asset: string;
  staked: string;
  deposited: string;
  claimed: string;
  stakes: number;
};

export type StakingAction =
  | { action: "status"; asset?: string }
  | {
      action: "stake";
      amount: string;
      asset?: string;
      /** The held note's identity: a note can only stake once. */
      commitment?: string;
      nullifier?: string;
    }
  | { action: "advance"; height: number }
  | { action: "route"; amount: string; asset?: string }
  | { action: "claim"; asset?: string; id?: string; amount?: string }
  | { action: "unstake"; asset?: string; id?: string };

export type AmmAction = { venue?: string } & (
  | { action: "status" }
  | { action: "reset"; asset_a?: string; asset_b?: string }
  | { action: "add"; asset_a: string; asset_b: string; amount_a: string; amount_b: string }
  | { action: "remove"; asset_a: string; asset_b: string; shares: string }
  | { action: "quote"; asset_a: string; asset_b: string; side: "a" | "b"; amount: string }
  | {
      action: "swap";
      asset_a: string;
      asset_b: string;
      side: "a" | "b";
      amount: string;
      min_out?: string;
      tolerance_bps?: number;
    }
  );

const VAULT_FIELDS = [
  "vault",
  "ratio",
  "pool",
  "pool_share",
  "total_debt",
  "total_collateral",
  "price",
  "price_source",
  "event",
  "error",
] as const;

const AMM_FIELDS = ["pools", "quote", "event", "error"] as const;
const AMM_POOL_FIELDS = ["pair", "pool", "price", "venue", "virtual"] as const;
const AMM_QUOTE_FIELDS = [
  "amount_in",
  "amount_out",
  "fee",
  "lp_fee",
  "reward_fee",
  "price_impact",
] as const;

export type MintMark = {
  /** The image, sealed to the asset id (hex nonce + ciphertext). */
  sealed: string;
  /** The issuer verifying key that signed the mark. */
  issuer_key: string;
};

export type AssetView = {
  id: string;
  name: string;
  symbol: string;
  decimals: number;
  minted: string;
  /** The policy's member key commitments; empty for an asset nothing can mint but the faucet. */
  policy: string[];
  /** How many members must approve a mint. */
  threshold: number;
  /** The supply cap, when one is fixed. */
  cap: string | null;
  /** The amount still mintable under the cap. */
  remaining: string | null;
  /** The per-record mint limit, when one is fixed. */
  mint_limit: string | null;
  /** The official mint mark, when a policy member published one. */
  mark: MintMark | null;
  /** The policy ended the mint: `minted` can never grow again. */
  renounced: boolean;
};

/** A sealed note produced by the devnet mint: enough to open it later. */
export type MintedNote = {
  asset: string;
  amount: string;
  commitment: string;
  envelope: { view_ct: string; spend_ct: string; counter: number };
  payload: string;
};

export type AssetState = {
  assets: AssetView[];
  minted: MintedNote | null;
  event: string | null;
  error: string | null;
};

export type AssetAction =
  | { action: "status" | "reset" }
  | {
      action: "register";
      name: string;
      symbol: string;
      decimals: number;
      /** A one-key policy: the shorthand the portal uses by default. */
      issuer?: string;
      /** Every member key commitment; takes the place of `issuer`. */
      policy?: string[];
      /** Raises the bar above the two-thirds quorum; never lowers it. */
      threshold?: number;
      /** The supply cap, a decimal string. */
      cap?: string;
      /** The per-record mint limit, a decimal string. */
      mint_limit?: string;
    }
  | {
      action: "mint";
      asset: string;
      amount: string;
      address: { view_pk: string; spend_pk: string };
      /** Required when the asset has a policy: one signing seed. */
      issuer_seed?: string;
      /** Several signing seeds, when the policy needs more than one signer. */
      issuer_seeds?: string[];
    }
  | {
      action: "mark";
      asset: string;
      sealed: string;
      issuer_key: string;
      signature: string;
    }
  | {
      /** The issuer-signed record that ends the mint; carried in a block. */
      action: "renounce";
      asset: string;
      renounce: string;
    };

const ASSET_FIELDS = ["assets", "minted", "event", "error"] as const;

/** One signed @handle claim, as the directory renders it. */
export type HandleEntry = {
  handle: string;
  address: { view_pk: string; spend_pk: string };
  verifying_key: string;
};

export type DirectoryState = {
  handles: HandleEntry[];
  /** The entry a lookup or registration returned, if any. */
  entry: HandleEntry | null;
  event: string | null;
  error: string | null;
};

export type DirectoryAction =
  | { action: "status" | "reset" }
  | { action: "lookup"; handle: string }
  | {
      action: "register";
      handle: string;
      address: { view_pk: string; spend_pk: string };
      verifying_key: string;
      signature: string;
    };

const DIRECTORY_FIELDS = ["handles", "entry", "event", "error"] as const;

function handleEntry(value: unknown, path: string): HandleEntry {
  const entry = object(value, path);
  exact(entry, path, ["handle", "address", "verifying_key"]);
  const address = object(entry.address, `${path}.address`);
  exact(address, `${path}.address`, ["view_pk", "spend_pk"]);
  return {
    handle: text(entry.handle, `${path}.handle`),
    address: {
      view_pk: text(address.view_pk, `${path}.address.view_pk`),
      spend_pk: text(address.spend_pk, `${path}.address.spend_pk`),
    },
    verifying_key: text(entry.verifying_key, `${path}.verifying_key`),
  };
}

export function decodeDirectoryState(value: unknown): DirectoryState {
  const state = object(value, "directory state");
  exact(state, "directory state", DIRECTORY_FIELDS);
  if (!Array.isArray(state.handles)) malformed("directory state.handles", "an array");
  return {
    handles: state.handles.map((entry, index) =>
      handleEntry(entry, `directory state.handles[${index}]`),
    ),
    entry: nullable(state.entry, (raw) => handleEntry(raw, "directory state.entry")),
    event: note(state.event, "directory state.event"),
    error: note(state.error, "directory state.error"),
  };
}

function collateralDebt(value: unknown, path: string): { collateral: string; debt: string } {
  const entry = object(value, path);
  exact(entry, path, ["collateral", "debt"]);
  return {
    collateral: wad(entry.collateral, `${path}.collateral`),
    debt: wad(entry.debt, `${path}.debt`),
  };
}

function stableCollateral(value: unknown, path: string): { stable: string; collateral: string } {
  const entry = object(value, path);
  exact(entry, path, ["stable", "collateral"]);
  return {
    stable: wad(entry.stable, `${path}.stable`),
    collateral: wad(entry.collateral, `${path}.collateral`),
  };
}

function reserves(value: unknown, path: string): { a: string; b: string; shares: string } {
  const entry = object(value, path);
  exact(entry, path, ["a", "b", "shares"]);
  return {
    a: wad(entry.a, `${path}.a`),
    b: wad(entry.b, `${path}.b`),
    shares: wad(entry.shares, `${path}.shares`),
  };
}

/** A human-readable outcome line, or null when there is none. */
function note(value: unknown, path: string): string | null {
  return nullable(value, (raw) => text(raw, path));
}

export function decodeVaultState(value: unknown): VaultState {
  const state = object(value, "vault state");
  exact(state, "vault state", VAULT_FIELDS);
  return {
    vault: nullable(state.vault, (raw) => collateralDebt(raw, "vault state.vault")),
    ratio: nullable(state.ratio, (raw) => wad(raw, "vault state.ratio")),
    pool: stableCollateral(state.pool, "vault state.pool"),
    pool_share: nullable(state.pool_share, (raw) => stableCollateral(raw, "vault state.pool_share")),
    total_debt: wad(state.total_debt, "vault state.total_debt"),
    total_collateral: wad(state.total_collateral, "vault state.total_collateral"),
    price: wad(state.price, "vault state.price"),
    price_source: priceSource(state.price_source, "vault state.price_source"),
    event: note(state.event, "vault state.event"),
    error: note(state.error, "vault state.error"),
  };
}

/** Where a vault price came from: the caller, or a signed feeder quorum. */
function priceSource(
  value: unknown,
  path: string,
): { kind: "caller" } | { kind: "quorum"; feeders: number; at: number } {
  const source = object(value, path);
  const kind = text(source.kind, `${path}.kind`);
  if (kind === "caller") {
    exact(source, path, ["kind"]);
    return { kind };
  }
  if (kind === "quorum") {
    exact(source, path, ["kind", "feeders", "at"]);
    return {
      kind,
      feeders: count(source.feeders, `${path}.feeders`),
      at: count(source.at, `${path}.at`),
    };
  }
  return malformed(`${path}.kind`, "caller or quorum");
}

function assetView(value: unknown, path: string): AssetView {
  const entry = object(value, path);
  exact(entry, path, [
    "id",
    "name",
    "symbol",
    "decimals",
    "minted",
    "policy",
    "threshold",
    "cap",
    "remaining",
    "mint_limit",
    "mark",
    "renounced",
  ]);
  return {
    id: text(entry.id, `${path}.id`),
    name: text(entry.name, `${path}.name`),
    symbol: text(entry.symbol, `${path}.symbol`),
    decimals: count(entry.decimals, `${path}.decimals`),
    minted: wad(entry.minted, `${path}.minted`),
    policy: list(entry.policy, `${path}.policy`, text),
    threshold: count(entry.threshold, `${path}.threshold`),
    cap: nullable(entry.cap, (raw) => wad(raw, `${path}.cap`)),
    remaining: nullable(entry.remaining, (raw) => wad(raw, `${path}.remaining`)),
    mint_limit: nullable(entry.mint_limit, (raw) => wad(raw, `${path}.mint_limit`)),
    renounced: flag(entry.renounced, `${path}.renounced`),
    mark: nullable(entry.mark, (raw) => {
      const mark = object(raw, `${path}.mark`);
      exact(mark, `${path}.mark`, ["sealed", "issuer_key"]);
      return {
        sealed: text(mark.sealed, `${path}.mark.sealed`),
        issuer_key: text(mark.issuer_key, `${path}.mark.issuer_key`),
      };
    }),
  };
}

function mintedNote(value: unknown, path: string): MintedNote {
  const entry = object(value, path);
  exact(entry, path, ["asset", "amount", "commitment", "envelope", "payload"]);
  const envelope = object(entry.envelope, `${path}.envelope`);
  exact(envelope, `${path}.envelope`, ["view_ct", "spend_ct", "counter"]);
  return {
    asset: text(entry.asset, `${path}.asset`),
    amount: wad(entry.amount, `${path}.amount`),
    commitment: text(entry.commitment, `${path}.commitment`),
    envelope: {
      view_ct: text(envelope.view_ct, `${path}.envelope.view_ct`),
      spend_ct: text(envelope.spend_ct, `${path}.envelope.spend_ct`),
      counter: count(envelope.counter, `${path}.envelope.counter`),
    },
    payload: text(entry.payload, `${path}.payload`),
  };
}

export function decodeAssetState(value: unknown): AssetState {
  const state = object(value, "asset state");
  exact(state, "asset state", ASSET_FIELDS);
  if (!Array.isArray(state.assets)) malformed("asset state.assets", "an array");
  return {
    assets: state.assets.map((asset, index) => assetView(asset, `asset state.assets[${index}]`)),
    minted: nullable(state.minted, (raw) => mintedNote(raw, "asset state.minted")),
    event: note(state.event, "asset state.event"),
    error: note(state.error, "asset state.error"),
  };
}

function ammPool(value: unknown, path: string): AmmPoolView {
  const entry = object(value, path);
  exact(entry, path, AMM_POOL_FIELDS);
  const pair = object(entry.pair, `${path}.pair`);
  exact(pair, `${path}.pair`, ["a", "b"]);
  return {
    pair: { a: text(pair.a, `${path}.pair.a`), b: text(pair.b, `${path}.pair.b`) },
    venue: text(entry.venue, `${path}.venue`),
    pool: reserves(entry.pool, `${path}.pool`),
    virtual: depth(entry.virtual, `${path}.virtual`),
    price: nullable(entry.price, (raw) => wad(raw, `${path}.price`)),
  };
}

function depth(value: unknown, path: string): { a: string; b: string } {
  const entry = object(value, path);
  exact(entry, path, ["a", "b"]);
  return { a: wad(entry.a, `${path}.a`), b: wad(entry.b, `${path}.b`) };
}

function ammQuote(value: unknown, path: string): AmmQuote {
  const entry = object(value, path);
  exact(entry, path, AMM_QUOTE_FIELDS);
  return {
    amount_in: wad(entry.amount_in, `${path}.amount_in`),
    amount_out: wad(entry.amount_out, `${path}.amount_out`),
    fee: wad(entry.fee, `${path}.fee`),
    lp_fee: wad(entry.lp_fee, `${path}.lp_fee`),
    reward_fee: wad(entry.reward_fee, `${path}.reward_fee`),
    price_impact: wad(entry.price_impact, `${path}.price_impact`),
  };
}

const STAKING_FIELDS = [
  "asset",
  "height",
  "account",
  "stakes",
  "lanes",
  "event",
  "error",
] as const;
const LANE_FIELDS = ["asset", "staked", "deposited", "claimed", "stakes"] as const;
const STAKING_ACCOUNT_FIELDS = ["staked", "index", "deposited", "claimed"] as const;
const STAKE_FIELDS = [
  "id",
  "amount",
  "stake_height",
  "earning_since",
  "unlock_height",
  "active",
  "accrued",
] as const;

function stakeView(value: unknown, path: string): StakeView {
  const stake = object(value, path);
  exact(stake, path, STAKE_FIELDS);
  return {
    id: text(stake.id, `${path}.id`),
    amount: wad(stake.amount, `${path}.amount`),
    stake_height: wad(stake.stake_height, `${path}.stake_height`),
    earning_since: wad(stake.earning_since, `${path}.earning_since`),
    unlock_height: wad(stake.unlock_height, `${path}.unlock_height`),
    active: flag(stake.active, `${path}.active`),
    accrued: wad(stake.accrued, `${path}.accrued`),
  };
}

export function decodeStakingState(value: unknown): StakingState {
  const state = object(value, "staking state");
  exact(state, "staking state", STAKING_FIELDS);
  const account = object(state.account, "staking state.account");
  exact(account, "staking state.account", STAKING_ACCOUNT_FIELDS);
  if (!Array.isArray(state.stakes)) malformed("staking state.stakes", "an array");
  if (!Array.isArray(state.lanes)) malformed("staking state.lanes", "an array");
  return {
    asset: text(state.asset, "staking state.asset"),
    height: wad(state.height, "staking state.height"),
    account: {
      staked: wad(account.staked, "staking state.account.staked"),
      index: wad(account.index, "staking state.account.index"),
      deposited: wad(account.deposited, "staking state.account.deposited"),
      claimed: wad(account.claimed, "staking state.account.claimed"),
    },
    stakes: state.stakes.map((stake, index) => stakeView(stake, `staking state.stakes[${index}]`)),
    lanes: state.lanes.map((lane, index) => stakeLane(lane, `staking state.lanes[${index}]`)),
    event: note(state.event, "staking state.event"),
    error: note(state.error, "staking state.error"),
  };
}

function stakeLane(value: unknown, path: string): StakeLaneView {
  const lane = object(value, path);
  exact(lane, path, LANE_FIELDS);
  return {
    asset: text(lane.asset, `${path}.asset`),
    staked: wad(lane.staked, `${path}.staked`),
    deposited: wad(lane.deposited, `${path}.deposited`),
    claimed: wad(lane.claimed, `${path}.claimed`),
    stakes: count(lane.stakes, `${path}.stakes`),
  };
}

export function decodeAmmState(value: unknown): AmmState {
  const state = object(value, "pool state");
  exact(state, "pool state", AMM_FIELDS);
  if (!Array.isArray(state.pools)) malformed("pool state.pools", "an array");
  return {
    pools: state.pools.map((pool, index) => ammPool(pool, `pool state.pools[${index}]`)),
    quote: nullable(state.quote, (raw) => ammQuote(raw, "pool state.quote")),
    event: note(state.event, "pool state.event"),
    error: note(state.error, "pool state.error"),
  };
}
