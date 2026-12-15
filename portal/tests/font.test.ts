/**
 * The typeface gate: STALPH covers what the UI ships, or the gap is known.
 *
 * STALPH is the app's voice but ships a single 400 cut over a small glyph
 * set. This test parses the TTF's cmap (no dependencies) and checks every
 * character that appears in `portal/src` against it: each one is either drawn
 * by STALPH or listed in FALLBACK, which the browser renders with the sans
 * fallback. A new character that neither covers fails here with its code
 * point, so a missing glyph can never ship silently.
 *
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import test from "node:test";

const FONT = new URL("../public/fonts/stalph.ttf", import.meta.url);
const SOURCE = new URL("../src/", import.meta.url);

/** Code points the font does not draw; the sans fallback renders them. */
const FALLBACK = new Set([
  "<", ">", "[", "\\", "]", "^", "_", "`", "{", "|", "}",
  "·", "…", "→", "↑", "↓", "–", "−", "•", "×", "□", "⌘", "⌥", "Σ",
]);

/** The code points a TrueType `cmap` maps, from its format 4 and 12 subtables. */
function cmapCodepoints(file: URL): Set<number> {
  const bytes = readFileSync(file);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tables = view.getUint16(4);
  let cmap: { offset: number; length: number } | null = null;
  for (let index = 0; index < tables; index += 1) {
    const record = 12 + index * 16;
    const tag = String.fromCharCode(...bytes.subarray(record, record + 4));
    if (tag === "cmap") {
      cmap = { offset: view.getUint32(record + 8), length: view.getUint32(record + 12) };
    }
  }
  assert.ok(cmap, "the font has a cmap table");
  const subtables = view.getUint16(cmap.offset + 2);
  const points = new Set<number>();
  for (let index = 0; index < subtables; index += 1) {
    const record = cmap.offset + 4 + index * 8;
    const offset = cmap.offset + view.getUint32(record + 4);
    const format = view.getUint16(offset);
    if (format === 4) {
      const segments = view.getUint16(offset + 6) / 2;
      const ends = offset + 14;
      const starts = ends + segments * 2 + 2;
      for (let segment = 0; segment < segments; segment += 1) {
        const end = view.getUint16(ends + segment * 2);
        const start = view.getUint16(starts + segment * 2);
        for (let point = start; point <= end && point !== 0xffff; point += 1) points.add(point);
      }
    } else if (format === 12) {
      const groups = view.getUint32(offset + 12);
      for (let group = 0; group < groups; group += 1) {
        const record = offset + 16 + group * 12;
        const start = view.getUint32(record);
        const end = view.getUint32(record + 4);
        for (let point = start; point <= end && point - start < 10_000; point += 1) points.add(point);
      }
    }
  }
  return points;
}

/** Every character that appears in the portal's TypeScript and CSS. */
function sourceCharacters(): Set<string> {
  const characters = new Set<string>();
  const walk = (directory: URL): void => {
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      const child = new URL(`${entry.name}${entry.isDirectory() ? "/" : ""}`, directory);
      if (entry.isDirectory()) walk(child);
      else if (/\.(ts|css)$/.test(entry.name)) {
        for (const character of readFileSync(child, "utf8")) characters.add(character);
      }
    }
  };
  walk(SOURCE);
  return characters;
}

const covered = cmapCodepoints(FONT);

test("the font parses and covers the prose core", () => {
  assert.ok(covered.size > 60, `a cmap with glyphs: ${covered.size}`);
  for (const character of "AaZz09 .,:;!?'\"()-/&") {
    assert.ok(covered.has(character.codePointAt(0) ?? 0), `covers ${JSON.stringify(character)}`);
  }
});

test("every character in the portal is drawn or knowingly falls back", () => {
  const missing: string[] = [];
  for (const character of sourceCharacters()) {
    const point = character.codePointAt(0) ?? 0;
    // Control characters (newlines, tabs) are layout, not glyphs.
    if (point < 0x20) continue;
    if (covered.has(point) || FALLBACK.has(character)) continue;
    missing.push(`${JSON.stringify(character)} U+${point.toString(16).toUpperCase().padStart(4, "0")}`);
  }
  assert.deepEqual(missing, [], `not drawn by STALPH and not in FALLBACK: ${missing.join(", ")}`);
});

test("the fallback list is honest: every entry is used and absent from the font", () => {
  const used = sourceCharacters();
  for (const character of FALLBACK) {
    assert.ok(!covered.has(character.codePointAt(0) ?? 0), `${JSON.stringify(character)} is drawn by the font: drop it from FALLBACK`);
    assert.ok(used.has(character), `${JSON.stringify(character)} is in FALLBACK but never used: drop it`);
  }
});
