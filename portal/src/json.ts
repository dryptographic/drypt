/**
 * Strict JSON readers shared by the contract mirrors (`wire.ts` for
 * `drypt-rpc`, `sandbox.ts` for the vault and pool sandboxes).
 *
 * The portal trusts nothing it receives: every field is checked by name and
 * type, and a shape with an unknown, missing or mistyped field is rejected
 * instead of being half-read.
 */

export type Json = Record<string, unknown>;

export function malformed(path: string, expected: string): never {
  throw new Error(`Malformed ${path}: expected ${expected}.`);
}

export function object(value: unknown, path: string): Json {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    malformed(path, "an object");
  }
  return value as Json;
}

/** Rejects unknown fields as well as missing ones, so drift cannot hide. */
export function exact(value: Json, path: string, fields: readonly string[]): void {
  const actual = Object.keys(value).sort();
  const expected = [...fields].sort();
  if (actual.length !== expected.length || actual.some((field, index) => field !== expected[index])) {
    malformed(path, `exactly the fields ${expected.join(", ")}`);
  }
}

export function text(value: unknown, path: string): string {
  if (typeof value !== "string") malformed(path, "a string");
  return value;
}

export function flag(value: unknown, path: string): boolean {
  if (typeof value !== "boolean") malformed(path, "a boolean");
  return value;
}

/** Rust `u64` counters, limited to what a JS number holds exactly. */
export function count(value: unknown, path: string): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) {
    malformed(path, "a non-negative safe integer");
  }
  return value;
}

/** Rust `i32` error code. */
export function errorCode(value: unknown, path: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < -(2 ** 31) || value > 2 ** 31 - 1) {
    malformed(path, "a 32-bit signed integer");
  }
  return value;
}

const WAD = /^(0|[1-9][0-9]*)$/;

/**
 * A `u128` fixed-point amount rendered as a decimal string. Checked as a
 * canonical unsigned integer literal: no sign, no leading zeros, no fraction.
 */
export function wad(value: unknown, path: string): string {
  const raw = text(value, path);
  if (!WAD.test(raw)) malformed(path, "a decimal unsigned integer");
  return raw;
}

export function nullable<T>(value: unknown, read: (value: unknown) => T): T | null {
  return value === null ? null : read(value);
}

/** Reads an array, checking every entry with `read` at its own path. */
export function list<T>(
  value: unknown,
  path: string,
  read: (value: unknown, path: string) => T,
): T[] {
  if (!Array.isArray(value)) malformed(path, "an array");
  return value.map((entry, index) => read(entry, `${path}[${index}]`));
}
