/**
 * Transport for the drypt-rpc contract (crates/drypt-rpc) plus the vault and
 * pool sandboxes served by `drypt serve`.
 *
 * The contract itself, types, request builders, strict decoders, lives in
 * `wire.ts`, which is the half pinned to the Rust fixture. This file only
 * chooses where a request runs (HTTP or the in-page wasm node) and unwraps the
 * answer.
 */

import {
  decodeAmmState,
  decodeAssetState,
  decodeDirectoryState,
  decodeStakingState,
  decodeVaultState,
} from "./sandbox";
import type {
  AmmAction,
  AmmState,
  AssetAction,
  AssetState,
  DirectoryAction,
  DirectoryState,
  StakingAction,
  StakingState,
  VaultAction,
  VaultState,
} from "./sandbox";
import { handleWasm } from "./wasm";
import {
  RpcCode,
  assetRequest,
  assetsRequest,
  blockRequest,
  blocksRequest,
  decodeResponse,
  draftRequest,
  noteRequest,
  nullifierRequest,
  poolsRequest,
  seriesRequest,
  statusRequest,
  submitRequest,
} from "./wire";
import type {
  AssetSeries,
  AssetView as WireAssetView,
  BlockView,
  BlockWindow,
  NoteView,
  NullifierView,
  PoolView,
  RpcError,
  Status,
} from "./wire";

export type {
  AssetSeries,
  BlockHead,
  BlockView,
  BlockWindow,
  NoteView,
  NullifierView,
  PoolView,
  RpcError,
  Status,
} from "./wire";
export type {
  AmmAction,
  AmmState,
  AssetAction,
  AssetState,
  AssetView,
  DirectoryAction,
  DirectoryState,
  HandleEntry,
  MintedNote,
  MintMark,
  VaultAction,
  VaultState,
} from "./sandbox";

// Vite defines `import.meta.env`; other runtimes (the test harness) do not.
let endpoint: string = import.meta.env?.VITE_DRYPT_ENDPOINT ?? "";

let transport: "http" | "wasm" = "http";

/** The bearer token `drypt serve` requires when DRYPT_SERVE_TOKEN is set. */
let authToken: string = import.meta.env?.VITE_DRYPT_TOKEN ?? "";

/**
 * Selects where `/rpc` requests run: the HTTP node (default) or the in-page
 * wasm node. The vault sandbox always stays on HTTP because it is served by
 * `drypt serve`, not by the node contract.
 */
export function setTransport(next: "http" | "wasm"): void {
  transport = next;
}

/**
 * Overrides the node base URL. The desktop shell calls this with the endpoint
 * it has stored; the web build keeps the Vite proxy or build-time default.
 */
export function setEndpoint(base: string): void {
  endpoint = base.replace(/\/+$/, "");
}

/** The node base URL in use; empty when requests go through the Vite proxy. */
export function nodeEndpoint(): string {
  return endpoint;
}

/**
 * Sets the token sent as `Authorization: Bearer` on every POST. The web build
 * reads `VITE_DRYPT_TOKEN`; the desktop shell can call this with a secret it
 * holds instead of embedding one in the bundle.
 */
export function setAuthToken(token: string): void {
  authToken = token.trim();
}

/** The bearer token this session sends; empty when none is set. */
export function currentAuthToken(): string {
  return authToken;
}

function authHeaders(): Record<string, string> {
  return authToken ? { authorization: `Bearer ${authToken}` } : {};
}

function headers(): Record<string, string> {
  return { "content-type": "application/json", ...authHeaders() };
}

/**
 * A transport failure that knows which node it dialed, so every screen can
 * name the endpoint instead of guessing. In dev, where requests go through
 * the Vite proxy, `endpoint` says so instead of being blank.
 */
export class NodeError extends Error {
  readonly endpoint: string;

  constructor(endpoint: string, detail: string) {
    super(detail);
    this.name = "NodeError";
    this.endpoint = endpoint || "the node this build talks to";
  }
}

/** How long one node request may take before it is aborted. */
export const REQUEST_TIMEOUT_MS = 15_000;

/**
 * `fetch` with a deadline: a hung node must not leave a screen spinning, or
 * the node chip's poll permanently busy. The abort surfaces as a NodeError
 * that names the timeout instead of a generic outage.
 */
async function request(url: string, init: RequestInit): Promise<Response> {
  const controller = new AbortController();
  const timer = window.setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS);
  try {
    return await fetch(url, { ...init, signal: controller.signal });
  } catch {
    throw new NodeError(
      endpoint,
      controller.signal.aborted
        ? `Node did not answer within ${REQUEST_TIMEOUT_MS / 1000}s.`
        : "Node unreachable.",
    );
  } finally {
    window.clearTimeout(timer);
  }
}

async function post(path: string, body: unknown): Promise<unknown> {
  if (transport === "wasm" && path === "/rpc") {
    const answer = handleWasm(JSON.stringify(body));
    if (answer !== null) {
      try {
        return JSON.parse(answer) as unknown;
      } catch {
        throw new Error("Wasm node sent a malformed response.");
      }
    }
  }
  const response = await request(`${endpoint}${path}`, {
    method: "POST",
    headers: headers(),
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    // The body carries the server's own reason (401, 403, 413, 415): say it
    // instead of throwing a bare status away.
    const detail = (await response.text().catch(() => "")).trim();
    throw new NodeError(
      endpoint,
      detail ? `Node answered ${response.status}: ${detail}` : `Node answered ${response.status}.`,
    );
  }
  try {
    return (await response.json()) as unknown;
  } catch {
    throw new NodeError(endpoint, "Node sent a malformed response.");
  }
}

/**
 * A node answer that carried an error envelope, with its code kept.
 *
 * The code is the contract's own classification (`RpcCode`), so a caller can
 * tell a rejected block from an unreadable request without matching on the
 * message text, which is free-form.
 */
export class RpcFailure extends Error {
  readonly code: number;

  constructor(error: RpcError) {
    super(error.message);
    this.name = "RpcFailure";
    this.code = error.code;
  }
}

function failed(envelope: { error: RpcError }): Error {
  return new RpcFailure(envelope.error);
}

/**
 * One sentence for a failed node call, naming the class of failure when the
 * node said which one it was. Ordinary errors pass through unchanged.
 */
export function rpcDetail(error: unknown): string {
  if (!(error instanceof RpcFailure)) {
    return error instanceof Error ? error.message : String(error);
  }
  switch (error.code) {
    case RpcCode.UNKNOWN_NOTE:
      return `The node does not know that note: ${error.message}`;
    case RpcCode.BLOCK_REJECTED:
      return `The node rejected the block: ${error.message}`;
    case RpcCode.PARSE_ERROR:
      return `The node could not read the request: ${error.message}`;
    case RpcCode.INVALID_REQUEST:
      return `The node refused the request: ${error.message}`;
    case RpcCode.INTERNAL:
      return `The node failed internally: ${error.message}`;
    default:
      return error.message;
  }
}

/** The HTTP surface this portal needs from a node; kept in step with `drypt_rpc::API_LEVEL`. */
export const NODE_API = 8;

/** Liveness (`GET /health`), plus the wire protocol and API level. */
export async function fetchHealth(): Promise<{
  status: string;
  protocol: string;
  api: number;
  /** The network the node serves; empty on a build that predates it. */
  chain_id: string;
}> {
  const response = await request(`${endpoint}/health`, { headers: authHeaders() });
  if (!response.ok) {
    throw new NodeError(endpoint, `Node answered ${response.status} for /health.`);
  }
  let body: unknown;
  try {
    body = (await response.json()) as unknown;
  } catch {
    throw new NodeError(endpoint, "Node sent a malformed /health response.");
  }
  if (typeof body !== "object" || body === null) {
    throw new NodeError(endpoint, "Node sent a malformed /health response.");
  }
  const record = body as { status?: unknown; protocol?: unknown; api?: unknown; chain_id?: unknown };
  if (typeof record.status !== "string") {
    throw new NodeError(endpoint, "Node sent a malformed /health response.");
  }
  return {
    status: record.status,
    protocol: typeof record.protocol === "string" ? record.protocol : "",
    api: typeof record.api === "number" && Number.isSafeInteger(record.api) ? record.api : 0,
    chain_id: typeof record.chain_id === "string" ? record.chain_id : "",
  };
}

export async function fetchStatus(): Promise<Status> {
  const response = decodeResponse(await post("/rpc", statusRequest()));
  if ("error" in response) throw failed(response);
  if (!("status" in response)) throw new Error("Unexpected response to status.");
  return response.status;
}

/** The node's asset registry, ordered by id (the native unit is first). */
export async function fetchAssets(): Promise<WireAssetView[]> {
  const response = decodeResponse(await post("/rpc", assetsRequest()));
  if ("error" in response) throw failed(response);
  if (!("assets" in response)) throw new Error("Unexpected response to assets.");
  return response.assets;
}

/** One registered asset, or null when the id is unknown. */
export async function fetchAsset(id: string): Promise<WireAssetView | null> {
  const response = decodeResponse(await post("/rpc", assetRequest(id)));
  if ("error" in response) throw failed(response);
  if (!("asset" in response)) throw new Error("Unexpected response to asset.");
  return response.asset;
}

/** One block by height, or null for genesis and heights past the tip. */
export async function fetchBlock(height: number): Promise<BlockView | null> {
  const response = decodeResponse(await post("/rpc", blockRequest(height)));
  if ("error" in response) throw failed(response);
  if (!("block" in response)) throw new Error("Unexpected response to block.");
  return response.block;
}

/** A window of block summaries, oldest first. */
export async function fetchBlocks(from: number, count: number): Promise<BlockWindow> {
  const response = decodeResponse(await post("/rpc", blocksRequest(from, count)));
  if ("error" in response) throw failed(response);
  if (!("blocks" in response)) throw new Error("Unexpected response to blocks.");
  return response.blocks;
}

/**
 * The chain's own AMM pools, as the ledger enforces them. Distinct from the
 * Market's sandbox pools: this is what a block actually carries.
 */
export async function fetchPools(): Promise<PoolView[]> {
  const response = decodeResponse(await post("/rpc", poolsRequest()));
  if ("error" in response) throw failed(response);
  if (!("pools" in response)) throw new Error("Unexpected response to pools.");
  return response.pools;
}

/** Minted-supply history for every registered non-native asset, by id. */
export async function fetchSeries(): Promise<AssetSeries[]> {
  const response = decodeResponse(await post("/rpc", seriesRequest()));
  if ("error" in response) throw failed(response);
  if (!("series" in response)) throw new Error("Unexpected response to series.");
  return response.series;
}

/** Whether a nullifier is spent. */
export async function fetchNullifier(nullifier: string): Promise<NullifierView> {
  const response = decodeResponse(await post("/rpc", nullifierRequest(nullifier)));
  if ("error" in response) throw failed(response);
  if (!("nullifier" in response)) throw new Error("Unexpected response to nullifier.");
  return response.nullifier;
}

export async function fetchNote(commitment: string): Promise<NoteView | null> {
  const response = decodeResponse(await post("/rpc", noteRequest(commitment)));
  if ("error" in response) throw failed(response);
  if (!("note" in response)) throw new Error("Unexpected response to note.");
  return response.note;
}

/**
 * Asks the node for the next block over some notes and nullifiers without
 * applying it: the node owns the MMR, the wallet owns the nullifier.
 */
export async function draftBlock(
  notes: string[],
  nullifiers: string[],
  mints: string[] = [],
  renounces: string[] = [],
): Promise<{ block: string; height: number }> {
  const response = decodeResponse(
    await post("/rpc", draftRequest(notes, nullifiers, mints, renounces)),
  );
  if ("error" in response) throw failed(response);
  if (!("drafted" in response)) throw new Error("Unexpected response to draft.");
  return response.drafted;
}

export async function submitBlock(block: string): Promise<string> {
  const response = decodeResponse(await post("/rpc", submitRequest(block)));
  if ("error" in response) throw failed(response);
  if (!("submitted" in response)) throw new Error("Unexpected response to submit.");
  return response.submitted.block_id;
}

/** The vault sandbox is served by `drypt serve`, so its shape is not drypt-rpc. */
export async function vault(action: VaultAction): Promise<VaultState> {
  return decodeVaultState(await post("/vault", action));
}

/** The pool sandbox is served by `drypt serve`, so its shape is not drypt-rpc. */
export async function amm(action: AmmAction): Promise<AmmState> {
  return decodeAmmState(await post("/amm", action));
}

/** The staking sandbox is served by `drypt serve`, so its shape is not drypt-rpc. */
export async function staking(action: StakingAction): Promise<StakingState> {
  return decodeStakingState(await post("/staking", action));
}

/** The asset sandbox is served by `drypt serve`, so its shape is not drypt-rpc. */
export async function asset(action: AssetAction): Promise<AssetState> {
  return decodeAssetState(await post("/asset", action));
}

/** The signed @handle directory is served by `drypt serve`, not the RPC contract. */
export async function directory(action: DirectoryAction): Promise<DirectoryState> {
  return decodeDirectoryState(await post("/directory", action));
}
