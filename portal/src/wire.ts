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

import { count, errorCode, exact, malformed, object, text } from "./json.ts";

export type Status = {
  protocol: string;
  version: string;
  height: number;
  notes: number;
  notes_root: string;
  nullifier_root: string;
  tip: string;
};

export type NoteView = { commitment: string; index: number };

export type RpcError = { code: number; message: string };

/** A request to a drypt node, tagged by `method` exactly like the Rust enum. */
export type Request =
  | { method: "status" }
  | { method: "note"; params: { commitment: string } }
  | { method: "draft"; params: { notes: string[]; nullifiers: string[] } }
  | { method: "submit"; params: { block: string } };

/** A node response, tagged by its single variant name. */
export type Response =
  | { status: Status }
  | { note: NoteView | null }
  | { drafted: { block: string; height: number } }
  | { submitted: { block_id: string } }
  | { error: RpcError };

export function statusRequest(): Request {
  return { method: "status" };
}

export function noteRequest(commitment: string): Request {
  return { method: "note", params: { commitment } };
}

export function draftRequest(notes: string[], nullifiers: string[]): Request {
  return { method: "draft", params: { notes, nullifiers } };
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

export function decodeRpcError(value: unknown): RpcError {
  const error = object(value, "error");
  exact(error, "error", ["code", "message"]);
  return {
    code: errorCode(error.code, "error.code"),
    message: text(error.message, "error.message"),
  };
}

const RESPONSE_TAGS = ["status", "note", "drafted", "submitted", "error"] as const;

/** Validates one node response and returns it as the typed union. */
export function decodeResponse(value: unknown): Response {
  const envelope = object(value, "response");
  const tags = RESPONSE_TAGS.filter((tag) => tag in envelope);
  if (tags.length !== 1) {
    malformed("response", "exactly one of status, note, submitted, error");
  }
  const tag = tags[0];
  exact(envelope, "response", [tag]);
  switch (tag) {
    case "status":
      return { status: decodeStatus(envelope.status) };
    case "note":
      return { note: envelope.note === null ? null : decodeNoteView(envelope.note) };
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
    case "error":
      return { error: decodeRpcError(envelope.error) };
    default:
      return malformed("response", "a known tag");
  }
}
