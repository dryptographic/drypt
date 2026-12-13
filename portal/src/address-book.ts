/**
 * The address book: the people you send to, kept beside your notes.
 *
 * A drypt address is two long keys, and a typo in either is money sent to
 * nobody. Contacts live in the same custody document as notes (encrypted once
 * the vault is unlocked), and every entry is checked strictly on the way back
 * in - an address that no longer decodes is dropped, never guessed at.
 */

import { custodyValue, setCustodyValue } from "./custody.ts";
import { exact, malformed, object, text } from "./json.ts";

/** One saved recipient: a human label over a view/spend key pair. */
export type Contact = {
  label: string;
  view_pk: string;
  spend_pk: string;
  /** The @handle this address was found by, when there was one. */
  handle?: string;
};

/** The slice of localStorage the address book needs; tests pass a double. */
export type ContactStorage = Pick<Storage, "getItem" | "setItem">;

export const STORE_KEY = "drypt.addressbook.v1";

/** A contact list past this is a directory, not an address book. */
export const MAX_CONTACTS = 200;

const MAX_LABEL = 64;
const HEX = /^([0-9a-f]{2})+$/;

/** Canonical lower-case hex, so two spellings of one key stay one key. */
function key(value: unknown, path: string): string {
  const raw = text(value, path).toLowerCase();
  if (!HEX.test(raw)) malformed(path, "an even-length hex string");
  return raw;
}

function label(value: unknown): string {
  const raw = text(value, "contact.label").trim();
  if (raw.length === 0 || raw.length > MAX_LABEL) {
    malformed("contact.label", `a name of 1 to ${MAX_LABEL} characters`);
  }
  return raw;
}

/** Strictly reads one contact from parsed JSON. */
export function readContact(value: unknown): Contact {
  const entry = object(value, "contact");
  const fields = ["label", "view_pk", "spend_pk"];
  if (entry.handle !== undefined) fields.push("handle");
  exact(entry, "contact", fields);
  const contact: Contact = {
    label: label(entry.label),
    view_pk: key(entry.view_pk, "contact.view_pk"),
    spend_pk: key(entry.spend_pk, "contact.spend_pk"),
  };
  if (entry.handle !== undefined) {
    const handle = text(entry.handle, "contact.handle").trim();
    if (handle.length > 0) contact.handle = handle;
  }
  return contact;
}

/**
 * Reads the saved contacts, dropping entries that no longer decode.
 *
 * Storage is written whole by this module, so an undecodable entry means
 * tampering or a partial write from another version - it is skipped rather
 * than blocking the wallet, and never silently rewritten until the user acts.
 */
export function loadContacts(storage: ContactStorage = localStorage): Contact[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(custodyValue("contacts") ?? storage.getItem(STORE_KEY) ?? "[]");
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const contacts: Contact[] = [];
  for (const entry of parsed) {
    try {
      contacts.push(readContact(entry));
    } catch {
      continue;
    }
    if (contacts.length >= MAX_CONTACTS) break;
  }
  return contacts;
}

/** Persists the whole list. Throws (e.g. quota) so the screen can say so. */
export function saveContacts(contacts: Contact[], storage: ContactStorage = localStorage): void {
  const raw = JSON.stringify(contacts.slice(0, MAX_CONTACTS));
  if (!setCustodyValue("contacts", raw)) storage.setItem(STORE_KEY, raw);
}

/**
 * Adds a contact, replacing any entry with the same address: one address is
 * one person, and renaming them must not leave a stale duplicate behind.
 */
export function addContact(contacts: Contact[], contact: Contact): Contact[] {
  const kept = contacts.filter(
    (entry) => !(entry.view_pk === contact.view_pk && entry.spend_pk === contact.spend_pk),
  );
  return [contact, ...kept].slice(0, MAX_CONTACTS);
}

/** Removes the contact at exactly this address. */
export function removeContact(contacts: Contact[], view_pk: string, spend_pk: string): Contact[] {
  return contacts.filter((entry) => !(entry.view_pk === view_pk && entry.spend_pk === spend_pk));
}
