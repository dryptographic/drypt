/**
 * One small SVG for each image in the molecular language.
 *
 * The glyph is a handle, never a definition: each is drawn in the same
 * language (thin bonds, pale atoms, a caustic ring) so the primer reads as one
 * chemistry rather than eleven stickers. One element per glyph may carry an
 * animation class; the stylesheet owns the motion and turns it off under
 * prefers-reduced-motion.
 */

import { MARK_BLADE, MARK_DROPLET, MARK_INK, MARK_LIGHT } from "./mark.ts";

const SVG_NS = "http://www.w3.org/2000/svg";
const TAU = Math.PI * 2;

const STROKE = "rgba(169,186,225,0.65)";
const SOFT = "rgba(169,186,225,0.28)";
const PALE = "rgba(236,231,217,0.85)";
const PINK = "rgba(244,148,190,0.8)";
const CYAN = "rgba(159,216,232,0.75)";

function tag<K extends keyof SVGElementTagNameMap>(
  name: K,
  attributes: Record<string, string | number> = {},
): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, name) as SVGElementTagNameMap[K];
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, String(value));
  return node;
}

function circle(
  cx: number,
  cy: number,
  r: number,
  fill: string,
  extra: Record<string, string | number> = {},
): SVGCircleElement {
  return tag("circle", { cx, cy, r, fill, ...extra });
}

function line(x1: number, y1: number, x2: number, y2: number, stroke = STROKE): SVGLineElement {
  return tag("line", { x1, y1, x2, y2, stroke, "stroke-width": 1 });
}

function path(d: string, extra: Record<string, string | number> = {}): SVGPathElement {
  return tag("path", { d, fill: "none", stroke: STROKE, "stroke-width": 1, ...extra });
}

function group(attributes: Record<string, string | number>, ...children: SVGElement[]): SVGGElement {
  const node = tag("g", attributes);
  node.append(...children);
  return node;
}

/** The official mark, centered in the 64-unit glyph box. */
function markGlyph(): SVGElement[] {
  const scale = 0.055;
  const centered = group({ transform: `translate(${32 - 384 * scale} ${30 - 384 * scale}) scale(${scale})` });
  centered.append(
    tag("path", { d: MARK_DROPLET, fill: MARK_LIGHT }),
    tag("path", { d: MARK_BLADE, fill: MARK_INK }),
  );
  return [
    centered,
    tag("ellipse", { cx: 32, cy: 54, rx: 13, ry: 3.4, fill: "none", stroke: SOFT }),
  ];
}

const GLYPHS: Record<string, () => SVGElement[]> = {
  droplet: markGlyph,

  "condensation nucleus": () => [
    group(
      { class: "mg-orbit" },
      circle(32, 32, 16, "none", { stroke: SOFT, "stroke-dasharray": "2 4" }),
      circle(48, 32, 2.4, CYAN),
      circle(24, 32, 2.4, PINK),
      circle(32, 16, 2, PALE),
    ),
    circle(32, 32, 6, PALE, { class: "mg-pulse" }),
    circle(32, 32, 10, "none", { stroke: "rgba(169,186,225,0.2)" }),
    path("M10 50 Q18 44 24 46"),
    path("M54 50 Q46 44 40 46"),
  ],

  solute: () => [
    circle(32, 32, 22, "none", { stroke: SOFT, "stroke-dasharray": "3 5" }),
    circle(32, 32, 4.5, PALE, { class: "mg-pulse" }),
    circle(24, 26, 2.2, PINK),
    circle(40, 24, 1.8, CYAN),
    circle(38, 40, 2.2, PALE),
    circle(22, 38, 1.6, CYAN),
    circle(30, 44, 1.4, PINK),
  ],

  basin: () => [
    path("M12 28 Q32 58 52 28"),
    path("M17 33 Q32 40 47 33", { stroke: CYAN }),
    tag("ellipse", { cx: 32, cy: 33, rx: 8, ry: 2.4, fill: "none", stroke: SOFT }),
    tag("ellipse", { cx: 32, cy: 36, rx: 12, ry: 3.2, fill: "none", stroke: "rgba(169,186,225,0.14)" }),
    circle(32, 42, 2.2, PALE, { class: "mg-pulse" }),
  ],

  cloud: () => [
    circle(24, 27, 9, "rgba(169,186,225,0.16)"),
    circle(38, 25, 11, "rgba(169,186,225,0.16)"),
    circle(32, 33, 9, "rgba(169,186,225,0.16)"),
    path("M24 46 q2 4 0 6 q-2 -2 0 -6", { fill: PALE, stroke: "none" }),
    path("M32 50 q2 4 0 6 q-2 -2 0 -6", { fill: PALE, stroke: "none" }),
    path("M40 45 q2 4 0 6 q-2 -2 0 -6", { fill: PALE, stroke: "none" }),
  ],

  well: () => [
    tag("ellipse", { cx: 32, cy: 24, rx: 16, ry: 5, fill: "none", stroke: STROKE }),
    tag("ellipse", { cx: 32, cy: 24, rx: 10, ry: 3, fill: "none", stroke: SOFT }),
    tag("ellipse", { cx: 32, cy: 24, rx: 4.5, ry: 1.6, fill: CYAN }),
    line(16, 24, 16, 46, SOFT),
    line(48, 24, 48, 46, SOFT),
    path("M16 46 Q32 52 48 46", { stroke: SOFT }),
    line(32, 26, 32, 39, "rgba(169,186,225,0.4)"),
    tag("rect", { x: 28, y: 39, width: 8, height: 6, fill: "none", stroke: PALE }),
  ],

  estuary: () => [
    path("M10 12 Q26 26 32 36", { stroke: SOFT, class: "mg-flow" }),
    path("M54 12 Q38 26 32 36", { stroke: SOFT, class: "mg-flow" }),
    path("M32 36 Q22 44 14 52"),
    path("M32 36 Q42 44 50 52"),
    circle(32, 37, 2.4, PINK, { class: "mg-pulse" }),
    tag("ellipse", { cx: 32, cy: 52, rx: 20, ry: 3, fill: "none", stroke: "rgba(169,186,225,0.16)" }),
  ],

  freeze: () => {
    const spokes = [0, 1, 2, 3, 4, 5].map((index) => {
      const angle = (index / 6) * TAU - Math.PI / 2;
      const x = 32 + Math.cos(angle) * 17;
      const y = 32 + Math.sin(angle) * 17;
      return group({}, line(32, 32, x, y, SOFT), circle(x, y, 1.6, PALE));
    });
    return [
      ...spokes,
      circle(32, 32, 22, "none", { stroke: "rgba(169,186,225,0.1)" }),
      tag("rect", { x: 27, y: 27, width: 10, height: 10, fill: "none", stroke: CYAN }),
      circle(32, 32, 2, PINK, { class: "mg-pulse" }),
    ];
  },

  aquifer: () => [
    line(8, 20, 56, 20, "rgba(169,186,225,0.25)"),
    line(8, 28, 56, 28, SOFT),
    line(8, 40, 56, 40, SOFT),
    line(8, 48, 56, 48, "rgba(169,186,225,0.18)"),
    ...[16, 24, 32, 40, 48].map((x) => circle(x, 34, 1.6, CYAN)),
    path("M48 28 L56 28 L56 36", { stroke: PALE }),
    path("M56 38 q2 4 0 6 q-2 -2 0 -6", { fill: PALE, stroke: "none" }),
  ],

  tide: () => [
    path("M6 38 Q16 30 26 38 T46 38 T66 38", { stroke: CYAN }),
    path("M6 44 Q16 36 26 44 T46 44 T66 44", { stroke: SOFT }),
    circle(46, 18, 6, "none", { stroke: PALE }),
    line(8, 28, 56, 28, "rgba(236,231,217,0.25)"),
    path("M12 24 L8 28 L12 32", { stroke: PALE }),
  ],

  spring: () => [
    path("M32 54 C22 48 42 42 32 36 C22 30 42 24 32 18 C26 14 30 10 32 8"),
    tag("ellipse", { cx: 32, cy: 54, rx: 13, ry: 3, fill: "none", stroke: "rgba(169,186,225,0.18)" }),
    circle(36, 46, 1.6, CYAN),
    circle(28, 36, 1.6, PINK),
    circle(36, 26, 1.6, CYAN),
  ],
};

/** The glyph for one image name; the droplet stands in for an unknown one. */
export function moleculeGlyph(image: string): SVGSVGElement {
  const svg = tag("svg", {
    viewBox: "0 0 64 64",
    class: "molecule-glyph",
    "aria-hidden": "true",
    focusable: "false",
  });
  svg.append(circle(32, 32, 30, "none", { stroke: "rgba(169,186,225,0.1)" }));
  svg.append(...(GLYPHS[image] ?? GLYPHS.droplet)());
  return svg;
}
