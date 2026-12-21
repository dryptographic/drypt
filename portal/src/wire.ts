/**
 * The TypeScript mirror of `drypt-rpc` (crates/drypt-rpc/src/lib.rs).
 *
 * Types vanish at runtime, so the mirror also carries strict decoders: the
 * portal trusts nothing it receives, and every variant is checked by field
 * name and type. A response with an unknown, missing or mistyped field is
 * rejected instead of being half-read.
 *
 * `portal/tests/wire.test.ts` pins this file to a fixture rendered from the
 * Rust contract by `cargo test -p drypt-rpc`: if either side drifts, one of
 * the two suites fails.
 */

import { count, errorCode, exact, flag, list, malformed, nullable, object, text, wad } from "./json.ts";

/** The wire protocol this portal speaks; mirrored from `drypt_rpc::PROTOCOL_VERSION`. */
export const PROTOCOL_VERSION = "drypt/0";

export type Status = {
  protocol: string;
  version: string;
  height: number;
  notes: number;
  notes_root: string;
  nullifier_root: string;
  tip: string;
  /** Which network answered; blocks never cross it. */
  chain_id: string;
  /** The height of the highest block a quorum signed off, when tracked. */
  finalized_height: number | null;
  /** The id of that block, so one node can be checked against another. */
  finalized_block: string | null;
};

export type NoteView = { commitment: string; index: number };

/** One block: header fields plus the commitments and nullifiers it introduced. */
export type BlockView = {
  height: number;
  id: string;
  prev: string;
  notes_root: string;
  nullifier_root: string;
  notes: string[];
  nullifiers: string[];
  /** The canonical block encoding, so a node can relay what it indexed. */
  encoded: string;
};

/**
 * A block without its payload, for browsing the chain.
 *
 * `observed_at` is when the node first saw the block, Unix milliseconds. It
 * is node metadata, not consensus: a drypt header carries no clock. It is
 * null for a block stored before the node recorded arrival times.
 */
export type BlockHead = {
  height: number;
  id: string;
  notes: number;
  nullifiers: number;
  observed_at: number | null;
};

/** One point in an asset's minted-supply history. */
export type SeriesPoint = {
  /** The block that moved the total, or 0 for the genesis point. */
  height: number;
  /** When the node first saw that block, Unix milliseconds. */
  observed_at: number | null;
  /** Total minted after the block, a decimal string: it is a u128. */
  minted: string;
};

/** The minted-supply history of one asset, oldest first. */
export type AssetSeries = {
  id: string;
  symbol: string;
  /** Display precision, so a client can format a point. */
  decimals: number;
  points: SeriesPoint[];
};

/** A window of the chain, oldest first. `from` is the first height it holds. */
export type BlockWindow = { from: number; tip: number; blocks: BlockHead[] };

/** One nullifier's spend status. */
export type NullifierView = { nullifier: string; spent: boolean };

/**
 * One registered asset. `minted` is a decimal string: it is a u128.
 * `issuer` is the hex commitment to the issuer's key, or null when the asset
 * has none and can only be fauceted, never issued.
 */
export type AssetView = {
  id: string;
  name: string;
  symbol: string;
  decimals: number;
  minted: string;
  /** The policy's member key commitments; empty when the asset has none. */
  policy: string[];
  /** How many members must approve a mint. */
  threshold: number;
  /** The supply cap, when one is fixed. */
  cap: string | null;
  /** The amount still mintable under the cap. */
  remaining: string | null;
  /** The per-record mint limit, when one is fixed. */
  mint_limit: string | null;
  /** The policy ended the mint: `minted` can never grow again. */
  renounced: boolean;
};

/**
 * One minted AMM pool. `reserve_a` and `reserve_b` are decimal strings: they
 * are u128. `pair` is the canonical asset pair, so `reserve_a` belongs to
 * `pair[0]`. A minted pool has no LP shares, so none are reported.
 */
export type PoolView = {
  /** The pool program id. */
  key: string;
  pair: string[];
  venue: string;
  reserve_a: string;
  reserve_b: string;
  notes_a: number;
  notes_b: number;
};

export type RpcError = { code: number; message: string };

/**
 * The node's structured failure codes, mirrored from `RpcError` in
 * `crates/drypt-rpc`. Callers branch on these instead of matching messages.
 */
export const RpcCode = {
  INVALID_REQUEST: -32600,
  PARSE_ERROR: -32700,
  UNKNOWN_NOTE: -32001,
  BLOCK_REJECTED: -32002,
  INTERNAL: -32603,
} as const;

/** A request to a drypt node, tagged by `method` exactly like the Rust enum. */
export type Request =
  | { method: "status" }
  | { method: "pools" }
  | { method: "note"; params: { commitment: string } }
  | { method: "block"; params: { height: number } }
  | { method: "blocks"; params: { from: number; count: number } }
  | { method: "series" }
  | { method: "nullifier"; params: { nullifier: string } }
  | { method: "assets" }
  | { method: "asset"; params: { id: string } }
  | {
      method: "draft";
      params: {
        notes: string[];
        nullifiers: string[];
        mints: string[];
        renounces: string[];
        amm: string[];
      };
    }
  | { method: "submit"; params: { block: string } }
  | { method: "attest"; params: { attestation: string } }
  | { method: "witness" }
  | { method: "certificate" };

/** A node response, tagged by its single variant name. */
export type Response =
  | { status: Status }
  | { note: NoteView | null }
  | { block: BlockView | null }
  | { blocks: BlockWindow }
  | { series: AssetSeries[] }
  | { nullifier: NullifierView }
  | { assets: AssetView[] }
  | { asset: AssetView | null }
  | { pools: PoolView[] }
  | { drafted: { block: string; height: number } }
  | { submitted: { block_id: string } }
  | { attested: { height: number; finalized_height: number | null } }
  | { witness: { attestation: string | null } }
  | { certificate: { certificate: string | null } }
  | { error: RpcError };

export function statusRequest(): Request {
  return { method: "status" };
}

export function noteRequest(commitment: string): Request {
  return { method: "note", params: { commitment } };
}

export function blockRequest(height: number): Request {
  return { method: "block", params: { height } };
}

export function blocksRequest(from: number, count: number): Request {
  return { method: "blocks", params: { from, count } };
}

export function seriesRequest(): Request {
  return { method: "series" };
}

export function nullifierRequest(nullifier: string): Request {
  return { method: "nullifier", params: { nullifier } };
}

export function assetsRequest(): Request {
  return { method: "assets" };
}

export function assetRequest(id: string): Request {
  return { method: "asset", params: { id } };
}

export function poolsRequest(): Request {
  return { method: "pools" };
}

export function draftRequest(
  notes: string[],
  nullifiers: string[],
  mints: string[],
  renounces: string[] = [],
  amm: string[] = [],
): Request {
  return { method: "draft", params: { notes, nullifiers, mints, renounces, amm } };
}

export function submitRequest(block: string): Request {
  return { method: "submit", params: { block } };
}

export function encodeRequest(request: Request): string {
  return JSON.stringify(request);
}

const STATUS_FIELDS = [
  "protocol",
  "version",
  "height",
  "notes",
  "notes_root",
  "nullifier_root",
  "tip",
  "chain_id",
  "finalized_height",
  "finalized_block",
] as const;

export function decodeStatus(value: unknown): Status {
  const status = object(value, "status");
  exact(status, "status", STATUS_FIELDS);
  return {
    protocol: text(status.protocol, "status.protocol"),
    version: text(status.version, "status.version"),
    height: count(status.height, "status.height"),
    notes: count(status.notes, "status.notes"),
    notes_root: text(status.notes_root, "status.notes_root"),
    nullifier_root: text(status.nullifier_root, "status.nullifier_root"),
    tip: text(status.tip, "status.tip"),
    chain_id: text(status.chain_id, "status.chain_id"),
    finalized_height: nullable(status.finalized_height, (raw) =>
      count(raw, "status.finalized_height"),
    ),
    finalized_block: nullable(status.finalized_block, (raw) =>
      text(raw, "status.finalized_block"),
    ),
  };
}

export function decodeNoteView(value: unknown): NoteView {
  const note = object(value, "note");
  exact(note, "note", ["commitment", "index"]);
  return {
    commitment: text(note.commitment, "note.commitment"),
    index: count(note.index, "note.index"),
  };
}

function strings(value: unknown, path: string): string[] {
  if (!Array.isArray(value)) malformed(path, "an array");
  return value.map((entry, index) => text(entry, `${path}[${index}]`));
}

const BLOCK_FIELDS = [
  "height",
  "id",
  "prev",
  "notes_root",
  "nullifier_root",
  "notes",
  "nullifiers",
  "encoded",
] as const;

export function decodeBlockView(value: unknown): BlockView {
  const block = object(value, "block");
  exact(block, "block", BLOCK_FIELDS);
  return {
    height: count(block.height, "block.height"),
    id: text(block.id, "block.id"),
    prev: text(block.prev, "block.prev"),
    notes_root: text(block.notes_root, "block.notes_root"),
    nullifier_root: text(block.nullifier_root, "block.nullifier_root"),
    notes: strings(block.notes, "block.notes"),
    nullifiers: strings(block.nullifiers, "block.nullifiers"),
    encoded: text(block.encoded, "block.encoded"),
  };
}

export function decodeBlockHead(value: unknown): BlockHead {
  const head = object(value, "block head");
  exact(head, "block head", ["height", "id", "notes", "nullifiers", "observed_at"]);
  return {
    height: count(head.height, "block head.height"),
    id: text(head.id, "block head.id"),
    notes: count(head.notes, "block head.notes"),
    nullifiers: count(head.nullifiers, "block head.nullifiers"),
    observed_at: nullable(head.observed_at, (raw) => count(raw, "block head.observed_at")),
  };
}

export function decodeSeriesPoint(value: unknown): SeriesPoint {
  const point = object(value, "series point");
  exact(point, "series point", ["height", "observed_at", "minted"]);
  return {
    height: count(point.height, "series point.height"),
    observed_at: nullable(point.observed_at, (raw) => count(raw, "series point.observed_at")),
    minted: wad(point.minted, "series point.minted"),
  };
}

export function decodeAssetSeries(value: unknown): AssetSeries {
  const series = object(value, "asset series");
  exact(series, "asset series", ["id", "symbol", "decimals", "points"]);
  if (!Array.isArray(series.points)) malformed("asset series.points", "an array");
  return {
    id: text(series.id, "asset series.id"),
    symbol: text(series.symbol, "asset series.symbol"),
    decimals: count(series.decimals, "asset series.decimals"),
    points: series.points.map((point) => decodeSeriesPoint(point)),
  };
}

export function decodeBlockWindow(value: unknown): BlockWindow {
  const window = object(value, "blocks");
  exact(window, "blocks", ["from", "tip", "blocks"]);
  if (!Array.isArray(window.blocks)) malformed("blocks.blocks", "an array");
  return {
    from: count(window.from, "blocks.from"),
    tip: count(window.tip, "blocks.tip"),
    blocks: window.blocks.map((head) => decodeBlockHead(head)),
  };
}

export function decodeNullifierView(value: unknown): NullifierView {
  const nullifier = object(value, "nullifier");
  exact(nullifier, "nullifier", ["nullifier", "spent"]);
  if (typeof nullifier.spent !== "boolean") malformed("nullifier.spent", "a boolean");
  return {
    nullifier: text(nullifier.nullifier, "nullifier.nullifier"),
    spent: nullifier.spent,
  };
}

const ASSET_FIELDS = [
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
  "renounced",
] as const;

export function decodeAssetView(value: unknown): AssetView {
  const asset = object(value, "asset");
  exact(asset, "asset", ASSET_FIELDS);
  return {
    id: text(asset.id, "asset.id"),
    name: text(asset.name, "asset.name"),
    symbol: text(asset.symbol, "asset.symbol"),
    decimals: count(asset.decimals, "asset.decimals"),
    minted: wad(asset.minted, "asset.minted"),
    policy: list(asset.policy, "asset.policy", text),
    threshold: count(asset.threshold, "asset.threshold"),
    cap: nullable(asset.cap, (raw) => wad(raw, "asset.cap")),
    remaining: nullable(asset.remaining, (raw) => wad(raw, "asset.remaining")),
    mint_limit: nullable(asset.mint_limit, (raw) => wad(raw, "asset.mint_limit")),
    renounced: flag(asset.renounced, "asset.renounced"),
  };
}

const POOL_FIELDS = [
  "key",
  "pair",
  "venue",
  "reserve_a",
  "reserve_b",
  "notes_a",
  "notes_b",
] as const;

export function decodePoolView(value: unknown): PoolView {
  const pool = object(value, "pool");
  exact(pool, "pool", POOL_FIELDS);
  return {
    key: text(pool.key, "pool.key"),
    pair: strings(pool.pair, "pool.pair"),
    venue: text(pool.venue, "pool.venue"),
    reserve_a: wad(pool.reserve_a, "pool.reserve_a"),
    reserve_b: wad(pool.reserve_b, "pool.reserve_b"),
    notes_a: count(pool.notes_a, "pool.notes_a"),
    notes_b: count(pool.notes_b, "pool.notes_b"),
  };
}

export function decodeRpcError(value: unknown): RpcError {
  const error = object(value, "error");
  exact(error, "error", ["code", "message"]);
  return {
    code: errorCode(error.code, "error.code"),
    message: text(error.message, "error.message"),
  };
}

const RESPONSE_TAGS = [
  "status",
  "note",
  "block",
  "blocks",
  "series",
  "nullifier",
  "assets",
  "asset",
  "pools",
  "drafted",
  "submitted",
  "attested",
  "witness",
  "certificate",
  "error",
] as const;

/** Validates one node response and returns it as the typed union. */
export function decodeResponse(value: unknown): Response {
  const envelope = object(value, "response");
  // Own properties only: `in` would also see an inherited tag if anything in
  // the page ever polluted Object.prototype, and a valid answer would then be
  // rejected as ambiguous.
  const tags = RESPONSE_TAGS.filter((tag) => Object.hasOwn(envelope, tag));
  if (tags.length !== 1) {
    malformed("response", `exactly one of ${RESPONSE_TAGS.join(", ")}`);
  }
  const tag = tags[0];
  exact(envelope, "response", [tag]);
  switch (tag) {
    case "status":
      return { status: decodeStatus(envelope.status) };
    case "note":
      return { note: envelope.note === null ? null : decodeNoteView(envelope.note) };
    case "block":
      return { block: envelope.block === null ? null : decodeBlockView(envelope.block) };
    case "blocks":
      return { blocks: decodeBlockWindow(envelope.blocks) };
    case "series": {
      if (!Array.isArray(envelope.series)) malformed("series", "an array");
      return { series: envelope.series.map((entry) => decodeAssetSeries(entry)) };
    }
    case "nullifier":
      return { nullifier: decodeNullifierView(envelope.nullifier) };
    case "assets": {
      if (!Array.isArray(envelope.assets)) malformed("assets", "an array");
      return { assets: envelope.assets.map((entry) => decodeAssetView(entry)) };
    }
    case "asset":
      return { asset: envelope.asset === null ? null : decodeAssetView(envelope.asset) };
    case "pools": {
      if (!Array.isArray(envelope.pools)) malformed("pools", "an array");
      return { pools: envelope.pools.map((entry) => decodePoolView(entry)) };
    }
    case "drafted": {
      const drafted = object(envelope.drafted, "drafted");
      exact(drafted, "drafted", ["block", "height"]);
      return {
        drafted: {
          block: text(drafted.block, "drafted.block"),
          height: count(drafted.height, "drafted.height"),
        },
      };
    }
    case "submitted": {
      const submitted = object(envelope.submitted, "submitted");
      exact(submitted, "submitted", ["block_id"]);
      return { submitted: { block_id: text(submitted.block_id, "submitted.block_id") } };
    }
    case "attested": {
      const attested = object(envelope.attested, "attested");
      exact(attested, "attested", ["height", "finalized_height"]);
      return {
        attested: {
          height: count(attested.height, "attested.height"),
          finalized_height:
            attested.finalized_height === null
              ? null
              : count(attested.finalized_height, "attested.finalized_height"),
        },
      };
    }
    case "witness": {
      const witness = object(envelope.witness, "witness");
      exact(witness, "witness", ["attestation"]);
      return {
        witness: {
          attestation:
            witness.attestation === null
              ? null
              : text(witness.attestation, "witness.attestation"),
        },
      };
    }
    case "certificate": {
      const certificate = object(envelope.certificate, "certificate");
      exact(certificate, "certificate", ["certificate"]);
      return {
        certificate: {
          certificate:
            certificate.certificate === null
              ? null
              : text(certificate.certificate, "certificate.certificate"),
        },
      };
    }
    case "error":
      return { error: decodeRpcError(envelope.error) };
    default:
      return malformed("response", "a known tag");
  }
}
