/**
 * The wallet identity: the @handle a wallet claims, bound to its address.
 *
 * A handle is a name, not a key. The claim is signed by the wallet, the node
 * verifies that signature, and a claimed name can never be moved to another
 * address. What keeps the app safe is the same rule on the way back in: a
 * stored identity whose address is not the unlocked wallet's is a conflict to
 * surface, never a binding to overwrite.
 *
 * It lives in the encrypted custody document under the `identity` slot and is
 * decoded strictly, like every other stored value.
 */

import { custodyValue, profileSlot, setCustodyValue } from "./custody.ts";
import type { Slot } from "./custody.ts";
import { exact, malformed, object, text } from "./json.ts";

/** ML-KEM-768 public key: 1184 bytes, hex. */
const KEM_PK_HEX = 2_368;
/** ML-DSA-65 verifying key: 1952 bytes, hex. */
const DSA_VK_HEX = 3_904;
/** ML-DSA-65 signature: 3309 bytes, hex. */
const DSA_SIG_HEX = 6_618;

/** 3-20 characters: a letter first, then letters, digits or underscores. */
const HANDLE = /^[a-z][a-z0-9_]{2,19}$/;

const HEX = /^([0-9a-f]{2})+$/;

export type WalletAddress = { view_pk: string; spend_pk: string };

export type Identity = {
  /** Lower-case, no leading @. */
  handle: string;
  address: WalletAddress;
  verifying_key: string;
  signature: string;
  /** ISO 8601, when this page claimed the name. */
  claimed_at: string;
};

/**
 * The node's canonical form of a handle, or null when it would refuse it.
 * Mirrors `normalize_handle` in `drypt-rpc`.
 */
export function normalizeHandle(raw: string): string | null {
  const handle = raw.trim().replace(/^@/, "").toLowerCase();
  return HANDLE.test(handle) ? handle : null;
}

function hex(value: unknown, path: string, length: number): string {
  const raw = text(value, path).toLowerCase();
  if (!HEX.test(raw)) malformed(path, "an even-length hex string");
  if (raw.length !== length) malformed(path, `exactly ${length / 2} bytes of hex`);
  return raw;
}

/** Two addresses are the same wallet only when both keys match. */
export function sameAddress(a: WalletAddress, b: WalletAddress): boolean {
  return a.view_pk === b.view_pk && a.spend_pk === b.spend_pk;
}

/** Reads one identity from parsed JSON, rejecting anything off-shape. */
export function decodeIdentity(value: unknown): Identity {
  const record = object(value, "identity");
  exact(record, "identity", ["address", "claimed_at", "handle", "signature", "verifying_key"]);
  const handle = text(record.handle, "identity.handle");
  if (normalizeHandle(handle) !== handle) malformed("identity.handle", "a normalized handle");
  const address = object(record.address, "identity.address");
  exact(address, "identity.address", ["spend_pk", "view_pk"]);
  const claimed_at = text(record.claimed_at, "identity.claimed_at");
  if (Number.isNaN(Date.parse(claimed_at))) malformed("identity.claimed_at", "an ISO 8601 timestamp");
  return {
    handle,
    address: {
      view_pk: hex(address.view_pk, "identity.address.view_pk", KEM_PK_HEX),
      spend_pk: hex(address.spend_pk, "identity.address.spend_pk", KEM_PK_HEX),
    },
    verifying_key: hex(record.verifying_key, "identity.verifying_key", DSA_VK_HEX),
    signature: hex(record.signature, "identity.signature", DSA_SIG_HEX),
    claimed_at,
  };
}

/**
 * The stored identity, or null when there is none or it no longer decodes.
 * Corrupt JSON in the slot is surfaced once and cleared, so it does not sit
 * there looking like a valid-but-unreadable identity forever.
 */
export function loadIdentity(): Identity | null {
  return readIdentitySlot("identity");
}

function readIdentitySlot(slot: Slot): Identity | null {
  const raw = custodyValue(slot);
  if (raw === null) return null;
  try {
    return decodeIdentity(JSON.parse(raw));
  } catch {
    console.warn(`the stored ${slot} held invalid JSON; cleared it`);
    setCustodyValue(slot, "");
    return null;
  }
}

/**
 * The stored identity of any account in the vault, active or not. The
 * switcher and the gate use it to label every account by its @handle.
 */
export function loadProfileIdentity(name: string): Identity | null {
  const raw = profileSlot(name, "identity");
  if (raw === null || raw === "") return null;
  try {
    return decodeIdentity(JSON.parse(raw));
  } catch {
    // A background account's slot cannot be cleared from here (only the
    // active document is writable), so this one still reads as absent.
    return null;
  }
}

/** What an account is called on screen: its @handle, never its local key. */
export function profileLabel(name: string): string {
  const identity = loadProfileIdentity(name);
  return identity ? `@${identity.handle}` : "unclaimed account";
}

/** Persists the identity, re-checking it so a bad record is never written. */
export function saveIdentity(identity: Identity): boolean {
  return setCustodyValue("identity", JSON.stringify(decodeIdentity(identity)));
}

/** Forgets the identity (a reset, or a conflict the user chooses to abandon). */
export function clearIdentity(): boolean {
  return setCustodyValue("identity", "");
}
