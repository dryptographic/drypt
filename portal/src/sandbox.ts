/**
 * The TypeScript mirror of the `/vault` and `/amm` sandboxes served by
 * `drypt serve` (crates/drypt-cli).
 *
 * These shapes are not `drypt-rpc`: they are the stable engine and the pool
 * rendered as JSON for the Vault and Trade screens. Like `wire.ts`, the mirror
 * carries strict decoders - every field is checked by name and type, and a
 * shape with an unknown, missing or mistyped field is rejected instead of
 * being half-read.
 */

import { exact, malformed, nullable, object, text, wad, count } from "./json.ts";

export type VaultState = {
  vault: { collateral: string; debt: string } | null;
  ratio: string | null;
  pool: { stable: string; collateral: string };
  pool_share: { stable: string; collateral: string } | null;
  total_debt: string;
  total_collateral: string;
  price: string;
  event: string | null;
  error: string | null;
};

export type VaultAction =
  | { action: "reset" | "open" | "liquidate" | "status" | "claim"; price?: string }
  | { action: "deposit" | "mint" | "redeem" | "stability" | "unstake"; amount: string; price?: string };

export type AmmState = {
  pool: { a: string; b: string; shares: string };
  price: string | null;
  event: string | null;
  error: string | null;
};

export type AmmAction =
  | { action: "status" | "reset" }
  | { action: "add"; amount_a: string; amount_b: string }
  | { action: "remove"; shares: string }
  | { action: "swap"; side: "a" | "b"; amount: string; min_out: string };

const VAULT_FIELDS = [
  "vault",
  "ratio",
  "pool",
  "pool_share",
  "total_debt",
  "total_collateral",
  "price",
  "event",
  "error",
] as const;

const AMM_FIELDS = ["pool", "price", "event", "error"] as const;

export type AssetView = {
  id: string;
  name: string;
  symbol: string;
  decimals: number;
  minted: string;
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
  | { action: "register"; name: string; symbol: string; decimals: number }
  | {
      action: "mint";
      asset: string;
      amount: string;
      address: { view_pk: string; spend_pk: string };
    };

const ASSET_FIELDS = ["assets", "minted", "event", "error"] as const;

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
    event: note(state.event, "vault state.event"),
    error: note(state.error, "vault state.error"),
  };
}

function assetView(value: unknown, path: string): AssetView {
  const entry = object(value, path);
  exact(entry, path, ["id", "name", "symbol", "decimals", "minted"]);
  return {
    id: text(entry.id, `${path}.id`),
    name: text(entry.name, `${path}.name`),
    symbol: text(entry.symbol, `${path}.symbol`),
    decimals: count(entry.decimals, `${path}.decimals`),
    minted: wad(entry.minted, `${path}.minted`),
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

export function decodeAmmState(value: unknown): AmmState {
  const state = object(value, "pool state");
  exact(state, "pool state", AMM_FIELDS);
  return {
    pool: reserves(state.pool, "pool state.pool"),
    price: nullable(state.price, (raw) => wad(raw, "pool state.price")),
    event: note(state.event, "pool state.event"),
    error: note(state.error, "pool state.error"),
  };
}
