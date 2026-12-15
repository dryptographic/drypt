/**
 * The @handle directory's view logic, kept free of the DOM so it can be
 * tested directly.
 *
 * A handle is public by design - the node's directory returns every claim -
 * so filtering is a convenience, never a privacy boundary. Prefix matches
 * rank above substring matches, then the list is alphabetical.
 */

import type { HandleEntry } from "./sandbox.ts";

/** How many rows the browser renders at once. The directory may hold 4096. */
export const DIRECTORY_SHOWN = 50;

export function filterHandles(
  handles: readonly HandleEntry[],
  query: string,
  limit = DIRECTORY_SHOWN,
): HandleEntry[] {
  const needle = query.trim().replace(/^@+/, "").toLowerCase();
  const matches = needle
    ? handles.filter((entry) => entry.handle.toLowerCase().includes(needle))
    : [...handles];
  const rank = (entry: HandleEntry): number =>
    needle && entry.handle.toLowerCase().startsWith(needle) ? 0 : 1;
  return matches
    .sort((a, b) => rank(a) - rank(b) || a.handle.localeCompare(b.handle))
    .slice(0, limit);
}
