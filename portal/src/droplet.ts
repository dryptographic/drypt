/**
 * The drypt network as the life cycle of water.
 *
 * One 18-second loop in three verbs: gather, hold, answer.
 *
 *   0.00  vapour   water hangs in the air; seeds condense where it is thickest
 *   0.21  bond     six molecules arc together and fuse into one body
 *   0.31  drop     the mark resolves out of that mass and falls as a lens
 *   0.46  impact   crater, crown, jet, and trains of real ripples
 *   0.64  spiral   the rings shear into one arm: the ledger was in the water
 *   0.88  return   the arm unwinds and mist climbs back into the air
 *
 * The scene is a canvas because it is water, not a diagram: gradients,
 * additive caustics, a splash that obeys gravity. It is deterministic in the
 * loop clock (every particle is seeded per cycle, and the vapour and caustics
 * are periodic in the loop, so the last frame equals the first), caps device
 * pixel ratio at 2, pauses while hidden or off screen, and yields to a static
 * labelled SVG under `prefers-reduced-motion`.
 */

import {
  BEATS,
  BREATH_GAIN,
  crestAmplitude,
  crestRadius,
  joinPitch,
  MOTION,
  rgba,
  smoothstep,
  span,
} from "./droplet-motion.ts";
import { dropletMark, MARK_BLADE, MARK_DROPLET, MARK_INK, MARK_LIGHT, MARK_PINK } from "./mark.ts";
import { el } from "./ui.ts";

const SVG_NS = "http://www.w3.org/2000/svg";
const TAU = Math.PI * 2;
const LOOP_MS = 18_000;
const LOOP_S = LOOP_MS / 1000;

/** Where the pool surface sits, as a fraction of the stage height. */
const HORIZON = 0.64;
/** A water plane seen at an angle: rings are ellipses this flat. */
const FORESHORTEN = 0.32;
const GRAVITY = 900;
/** The drop touches the waterline here, in loop fraction. */
const IMPACT_T = BEATS.impact;
/** The mark's lowest point, as a fraction of its size below its centre. */
const MARK_TIP = 0.42;
/** The spiral arm, in fractions of the available radius. */
const ARM_INNER = 0.26;
const ARM_OUTER = 0.9;
const ARM_RINGS = 5;

const MONO = "ui-monospace, SFMono-Regular, Menlo, monospace";

/** Sprite colours: one cached glow per colour, alpha applied per draw. */
const GLOW_AIR = "rgba(169,186,225,0.45)";
const GLOW_BLUE = "rgba(107,132,189,0.5)";
const GLOW_ROSE = "rgba(243,149,190,0.35)";
const GLOW_CYAN = "rgba(159,216,232,0.3)";
const GLOW_LIGHT = "rgba(236,231,217,0.8)";
const SHAFT = "rgba(169,186,225,0.10)";

type Ring = { label: string; radius: number; nodes: number };

/** Fraction of the available radius, so the rings scale with the stage. */
const RINGS: Ring[] = [
  { label: "notes", radius: 0.34, nodes: 10 },
  { label: "nullifiers", radius: 0.62, nodes: 16 },
  { label: "assets · issuers", radius: 0.9, nodes: 22 },
];

/** The descent, top to bottom, kept for the reduced-motion still. */
const PHASES = [
  { name: "vapour", at: 0.1 },
  { name: "precipitation", at: 0.28 },
  { name: "seep", at: 0.46 },
  { name: "aquifer", at: 0.64 },
  { name: "spring", at: 0.84 },
];

function clamp(value: number, low: number, high: number): number {
  return Math.min(high, Math.max(low, value));
}

/** Deterministic uniform source, seeded per cycle. */
function mulberry(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

type Pt = { x: number; y: number };
type Splash = { x: number; y: number; vx: number; vy: number; r: number; age: number; life: number; tone: number };
type Crest = { age: number; target: number; tau: number; tone: number; drift: number };
type Mist = { x: number; y: number; vy: number; drift: number; age: number; life: number; r: number; seed: number };
type Vapour = { x: number; y: number; r: number; alpha: number; layer: number; phase: number; spin: number; rise: number };

/** The drop's place, size and deformation at one moment. */
type Anchor = { x: number; y: number; size: number; opacity: number; stretch: number; squash: number; fall: number; speed: number };

/** One of the six molecules that bond into the drop. */
type Molecule = { axis: number; side: number; phase: number; scale: number };

/** Inner-to-adjacent-outer node links, fixed by the ring counts. */
const BONDS: Array<[number, number, number]> = [];
for (let ring = 0; ring < RINGS.length - 1; ring += 1) {
  const inner = RINGS[ring].nodes;
  const outer = RINGS[ring + 1].nodes;
  for (let node = 0; node < inner; node += 1) {
    const first = Math.floor((node / inner) * outer);
    BONDS.push([ring, node, first], [ring, node, (first + 1) % outer]);
  }
}

/** Where a registry's beads begin in the arm's 48. */
const RING_START = RINGS.map((_, index) => RINGS.slice(0, index).reduce((sum, ring) => sum + ring.nodes, 0));

function ringOf(bead: number): number {
  if (bead >= RING_START[2]) return 2;
  if (bead >= RING_START[1]) return 1;
  return 0;
}

export type DropletOptions = {
  /** False renders only the calm caustic mark (the onboarding hero). */
  expandable?: boolean;
  /** False drops the explanatory paragraph (a host that already has a lede). */
  summary?: boolean;
};

export function mountDroplet(host: HTMLElement, options: DropletOptions = {}): () => void {
  if (options.expandable === false) {
    host.append(
      el(
        "div",
        { class: "droplet droplet-static" },
        el("div", { class: "droplet-caustic", "aria-hidden": "true" }, dropletMark(96)),
      ),
    );
    return () => undefined;
  }

  const reduced =
    typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  const canvas = document.createElement("canvas");
  canvas.className = "droplet-canvas";
  canvas.setAttribute("role", "img");
  canvas.setAttribute(
    "aria-label",
    "The drypt network as the life cycle of water: molecules gather out of vapour and bond into a droplet shaped like the drypt mark, it falls into a pool, the splash spreads into ripples that turn into a spiral of the notes, nullifiers, and assets and issuers registries, and mist rises back to the top",
  );

  const still = el("div", { class: "droplet-still" });
  if (reduced) {
    canvas.hidden = true;
    still.append(staticCycle());
  } else {
    still.hidden = true;
  }

  const stage = el(
    "div",
    { class: "droplet-stage" },
    canvas,
    still,
    options.summary === false
      ? ""
      : el(
          "p",
          { class: "droplet-summary" },
          "The money as water: vapour is issuance, precipitation is a mint, seep is the market, the aquifer is the ledger, the spring is your wallet. One drop bonds, falls, and the pool answers: each ripple is a registry, and the mist carries the cycle back to the top. A pulse marks a new block.",
        ),
  );
  host.append(el("div", { class: "droplet" }, stage));

  const context = canvas.getContext("2d");
  if (!context) {
    // No 2d context (a test harness, an exotic webview): show the labelled still.
    canvas.hidden = true;
    still.hidden = false;
    still.replaceChildren(staticCycle());
    return () => undefined;
  }

  if (reduced) return () => undefined;

  const ctx = context;
  let width = 0;
  let height = 0;
  let ratio = 1;
  let horizon = 0;
  let centerX = 0;
  /** The rings sit on the water, a little below the waterline. */
  let centerY = 0;
  let maxR = 0;
  /** Atom and splash sizes scale with the stage, never past a ceiling. */
  let unit = 1;

  let running = false;
  let frame = 0;
  let last = 0;
  let clock = 0;
  let cycle = -1;
  let previousT = 0;
  let impactAge = -1;
  /** The drop's size at contact: the crown and jet are cut from it. */
  let impactSize = 0;
  let mistClock = 0;
  let armPulse = -1;

  let splash: Splash[] = [];
  let crests: Crest[] = [];
  let mists: Mist[] = [];
  let vapour: Vapour[] = [];
  let crown: number[] = [];
  let random = mulberry(1);

  let sky: CanvasGradient | null = null;
  let pool: CanvasGradient | null = null;
  let waterline: CanvasGradient | null = null;
  let vignette: CanvasGradient | null = null;
  let vignetteSprite: HTMLCanvasElement | null = null;
  let lensGradient: CanvasGradient | null = null;
  let shellGradient: CanvasGradient | null = null;
  let gooGradient: CanvasGradient | null = null;

  type MarkPaths = { outer: Path2D; blade: Path2D };
  let paths: MarkPaths | null | undefined;

  const glows = new Map<string, HTMLCanvasElement>();
  let shaft: HTMLCanvasElement | null = null;

  /* The mark is assembled in two offscreen buffers: molecular mass in `goo`,
     the mark's faces in `shell`, then the one masks the other. */
  const goo = document.createElement("canvas");
  const gooCtx = goo.getContext("2d");
  const shell = document.createElement("canvas");
  const shellCtx = shell.getContext("2d");

  /** The arm's beads in the plan, set once per size. */
  let beads: Pt[] = [];
  let armSpacing = 0;

  /** Where each molecule condenses out of the vapour, set once per size. */
  let moleculeHome: Pt[] = [];

  const molecules: Molecule[] = [
    { axis: 0.1, side: -1, phase: 0.4, scale: 1 },
    { axis: 0.24, side: 1, phase: 2.1, scale: 0.86 },
    { axis: 0.37, side: -1, phase: 4.2, scale: 0.72 },
    { axis: 0.53, side: 1, phase: 1.2, scale: 0.94 },
    { axis: 0.7, side: -1, phase: 3.4, scale: 0.8 },
    { axis: 0.86, side: 1, phase: 5.1, scale: 0.9 },
  ];

  /** The official mark as Path2D, built once; null where Path2D is absent. */
  function iconPaths(): MarkPaths | null {
    if (paths !== undefined) return paths;
    paths =
      typeof Path2D === "undefined"
        ? null
        : { outer: new Path2D(MARK_DROPLET), blade: new Path2D(MARK_BLADE) };
    return paths;
  }

  /** A soft radial light, cached per color and drawn additively. */
  function glowSprite(color: string): HTMLCanvasElement {
    const cached = glows.get(color);
    if (cached) return cached;
    const sprite = document.createElement("canvas");
    sprite.width = 64;
    sprite.height = 64;
    const paint = sprite.getContext("2d");
    if (paint) {
      const gradient = paint.createRadialGradient(32, 32, 0, 32, 32, 32);
      gradient.addColorStop(0, color);
      gradient.addColorStop(0.42, color);
      gradient.addColorStop(1, "rgba(0,0,0,0)");
      paint.fillStyle = gradient;
      paint.fillRect(0, 0, 64, 64);
    }
    glows.set(color, sprite);
    return sprite;
  }

  function glow(x: number, y: number, radius: number, color: string, alpha: number): void {
    if (alpha <= 0.004 || radius <= 0) return;
    ctx.save();
    ctx.globalCompositeOperation = "lighter";
    ctx.globalAlpha = clamp(alpha, 0, 1);
    ctx.drawImage(glowSprite(color), x - radius, y - radius, radius * 2, radius * 2);
    ctx.restore();
  }

  /** The shaft of light under the falling drop: one cached ramp, clipped. */
  function shaftSprite(): HTMLCanvasElement {
    if (shaft) return shaft;
    const sprite = document.createElement("canvas");
    sprite.width = 8;
    sprite.height = 256;
    const paint = sprite.getContext("2d");
    if (paint) {
      const ramp = paint.createLinearGradient(0, 0, 0, 256);
      ramp.addColorStop(0, SHAFT);
      ramp.addColorStop(1, "rgba(169,186,225,0)");
      paint.fillStyle = ramp;
      paint.fillRect(0, 0, 8, 256);
    }
    shaft = sprite;
    return shaft;
  }

  function measure(): void {
    const next = stage.clientWidth;
    // Height is derived from width, so a width that has not moved needs no work.
    if (next === width && canvas.width > 0) return;
    ratio = Math.min(window.devicePixelRatio || 1, 2);
    width = Math.max(1, next);
    height = Math.max(190, Math.min(440, Math.round(width * 0.5)));
    canvas.width = Math.max(1, Math.round(width * ratio));
    canvas.height = Math.max(1, Math.round(height * ratio));
    canvas.style.height = `${height}px`;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);

    horizon = height * HORIZON;
    centerX = width / 2;
    centerY = horizon + height * 0.1;
    maxR = Math.min(width * 0.46, height * 0.58);
    unit = clamp(width / 880, 0.5, 1.15);

    sky = ctx.createLinearGradient(0, 0, 0, horizon);
    sky.addColorStop(0, "#05040c");
    sky.addColorStop(0.55, "#080a18");
    sky.addColorStop(1, "#0b1226");

    pool = ctx.createLinearGradient(0, horizon, 0, height);
    pool.addColorStop(0, "#0b1428");
    pool.addColorStop(0.5, "#081020");
    pool.addColorStop(1, "#05060e");

    waterline = ctx.createLinearGradient(0, 0, width, 0);
    waterline.addColorStop(0, "rgba(169,186,225,0)");
    waterline.addColorStop(0.5, "rgba(236,231,217,0.42)");
    waterline.addColorStop(1, "rgba(169,186,225,0)");

    vignette = ctx.createRadialGradient(
      centerX,
      height * 0.46,
      Math.min(width, height) * 0.22,
      centerX,
      height * 0.46,
      Math.max(width, height) * 0.72,
    );
    vignette.addColorStop(0, "rgba(0,0,0,0)");
    vignette.addColorStop(1, "rgba(0,0,0,0.55)");
    // Rasterize once per resize: a gradient fill re-evaluates every pixel
    // each frame, a blit of the same pixels does not.
    if (typeof document !== "undefined") {
      vignetteSprite = document.createElement("canvas");
      vignetteSprite.width = Math.max(1, Math.round(width * ratio));
      vignetteSprite.height = Math.max(1, Math.round(height * ratio));
      const spriteCtx = vignetteSprite.getContext("2d");
      if (spriteCtx) {
        spriteCtx.setTransform(ratio, 0, 0, ratio, 0, 0);
        spriteCtx.fillStyle = vignette;
        spriteCtx.fillRect(0, 0, width, height);
      } else {
        vignetteSprite = null;
      }
    }

    // The lens gradient lives in the mark's own 768-unit artboard, so one
    // gradient serves every size and position: it is never rebuilt per frame.
    lensGradient = gradientFor(ctx);
    if (shellCtx) {
      shellGradient = gradientFor(shellCtx);
      gooGradient = gooCtx ? radialUnit(gooCtx) : null;
    }

    for (const buffer of [goo, shell]) {
      buffer.width = canvas.width;
      buffer.height = canvas.height;
    }
    gooCtx?.setTransform(ratio, 0, 0, ratio, 0, 0);
    shellCtx?.setTransform(ratio, 0, 0, ratio, 0, 0);

    seedVapour();
    seedArm();
    seedMolecules();
    draw();
  }

  /** The drop's own light: cool at the crown, near-white where it leads. */
  function gradientFor(paint: CanvasRenderingContext2D): CanvasGradient {
    const gradient = paint.createLinearGradient(0, 60, 0, 730);
    gradient.addColorStop(0, "rgba(155,170,209,0.96)");
    gradient.addColorStop(0.52, "rgba(186,201,232,0.96)");
    gradient.addColorStop(0.86, "rgba(220,229,246,1)");
    gradient.addColorStop(1, "rgba(240,244,252,1)");
    return gradient;
  }

  /** One white halo of radius 1 at the origin: scaled into every goo blob. */
  function radialUnit(paint: CanvasRenderingContext2D): CanvasGradient {
    const gradient = paint.createRadialGradient(0, 0, 0, 0, 0, 1);
    gradient.addColorStop(0, "rgba(255,255,255,1)");
    gradient.addColorStop(0.55, "rgba(255,255,255,0.8)");
    gradient.addColorStop(1, "rgba(255,255,255,0)");
    return gradient;
  }

  /** The air: three parallax layers, each periodic in the loop. */
  function seedVapour(): void {
    const source = mulberry(9);
    const layers = [
      { count: 36, r: 2.2, alpha: 0.05, speed: 1 },
      { count: 24, r: 3.4, alpha: 0.08, speed: 2 },
      { count: 14, r: 5.2, alpha: 0.12, speed: 3 },
    ];
    vapour = [];
    layers.forEach((layer, index) => {
      for (let i = 0; i < layer.count; i += 1) {
        vapour.push({
          x: source() * width,
          y: source() * horizon,
          r: layer.r * (0.7 + source() * 0.6),
          alpha: layer.alpha * (0.6 + source() * 0.8),
          layer: index,
          phase: source() * TAU,
          // Whole turns and whole horizon-heights per loop: the seam is exact.
          spin: 1 + Math.floor(source() * 2),
          rise: layer.speed,
        });
      }
    });
  }

  /** Molecule homes: the thickest vapour, where two motes overlap. */
  function seedMolecules(): void {
    const pairs: Array<{ x: number; y: number; weight: number }> = [];
    for (let i = 0; i < vapour.length; i += 1) {
      for (let j = i + 1; j < vapour.length; j += 1) {
        const a = vapour[i];
        const b = vapour[j];
        const gap = Math.hypot(a.x - b.x, a.y - b.y);
        const touch = a.r + b.r + 6 * unit;
        if (gap > touch) continue;
        pairs.push({
          x: (a.x + b.x) / 2,
          y: (a.y + b.y) / 2,
          weight: (a.alpha + b.alpha) * (1 + a.layer + b.layer) * (1 - gap / touch),
        });
      }
    }
    pairs.sort((a, b) => b.weight - a.weight);
    const minGap = Math.min(width, horizon) * 0.14;
    moleculeHome = [];
    for (const pair of pairs) {
      if (moleculeHome.length >= molecules.length) break;
      if (moleculeHome.some((home) => Math.hypot(home.x - pair.x, home.y - pair.y) < minGap)) continue;
      moleculeHome.push({ x: pair.x, y: pair.y });
    }
    // Thin air can leave too few overlaps: fall back to the densest motes.
    const rest = [...vapour].sort((a, b) => b.alpha * (1 + b.layer) - a.alpha * (1 + a.layer));
    for (const mote of rest) {
      if (moleculeHome.length >= molecules.length) break;
      if (moleculeHome.some((home) => Math.hypot(home.x - mote.x, home.y - mote.y) < minGap * 0.6)) continue;
      moleculeHome.push({ x: mote.x, y: mote.y });
    }
    while (moleculeHome.length < molecules.length) moleculeHome.push({ x: centerX, y: horizon * 0.4 });
  }

  /** The spiral arm's beads, at equal arc length in the plan. */
  function seedArm(): void {
    armSpacing = ((ARM_OUTER - ARM_INNER) / (ARM_RINGS - 1)) * maxR;
    const inner = maxR * ARM_INNER;
    const outer = maxR * ARM_OUTER;
    const drift = armSpacing / TAU;
    const step = TAU / 96;
    const points: Array<{ x: number; y: number; s: number }> = [];
    let theta = 0;
    let length = 0;
    let previous = { x: inner, y: 0 };
    while (inner + drift * theta <= outer) {
      const r = inner + drift * theta;
      const at = { x: Math.cos(theta) * r, y: Math.sin(theta) * r };
      length += Math.hypot(at.x - previous.x, at.y - previous.y);
      points.push({ ...at, s: length });
      previous = at;
      theta += step;
    }
    const total = length;
    beads = [];
    for (let bead = 0; bead < 48; bead += 1) {
      const want = (bead / 48) * total;
      let index = 1;
      while (index < points.length - 1 && points[index].s < want) index += 1;
      const a = points[index - 1];
      const b = points[index];
      const k = clamp((want - a.s) / (b.s - a.s || 1), 0, 1);
      beads.push({ x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k });
    }
  }

  /** One bead on the arm, rotated by the pool's turn and laid flat. */
  function beadAt(index: number, turn: number, arm = 0): Pt {
    const plan = beads[index] ?? { x: 0, y: 0 };
    const angle = turn + arm;
    const cos = Math.cos(angle);
    const sin = Math.sin(angle);
    return {
      x: centerX + plan.x * cos - plan.y * sin,
      y: centerY + (plan.x * sin + plan.y * cos) * FORESHORTEN,
    };
  }

  /** The pool's rotation: solid body, ramping in and easing out at the seam. */
  function spinAngle(t: number): number {
    const spin = MOTION.spin(span(t, BEATS.spin, BEATS.spin + 0.055));
    return spin * 0.9 - (1 - smoothstep(BEATS.unwind, 0.99, t)) * 0.2;
  }

  /** The mark's point at an axis position: 0 at the belly, 1 at the point. */
  function markPoint(axis: number, side: number, anchor: Anchor): Pt {
    const scale = anchor.size / 768;
    const x = 351 + (420 - 351) * axis + side * 120;
    const y = 686 + (70 - 686) * axis;
    return { x: anchor.x + (x - 384) * scale, y: anchor.y + (y - 384) * scale };
  }

  /** Where a molecule is: condensing out of the vapour, then fusing into the mark. */
  function moleculeAt(index: number, t: number, anchor: Anchor): { x: number; y: number; merge: number } {
    const spec = molecules[index];
    const from = BEATS.cohesion + index * 0.01;
    const k = MOTION.draw(span(t, from, from + 0.0556));
    const target = markPoint(spec.axis, spec.side, anchor);
    const home = moleculeHome[index] ?? { x: anchor.x, y: anchor.y };
    const wanderX = Math.sin(t * TAU * 2 + spec.phase) * 6 * unit;
    const wanderY = Math.cos(t * TAU * 1.7 + spec.phase * 1.3) * 4 * unit;
    const swing = Math.sin(Math.PI * k) * spec.side * 26 * unit;
    return {
      x: home.x + (target.x - home.x) * k + wanderX * (1 - k) + swing,
      y: home.y + (target.y - home.y) * k + wanderY * (1 - k),
      merge: k,
    };
  }

  /** The drop's place, size and deformation at a loop fraction. */
  function dropAnchor(t: number): Anchor {
    const form = MOTION.skin(span(t, BEATS.cohesion, BEATS.mark));
    const held = t > BEATS.absorbed && t < BEATS.release;
    const breath = held ? MOTION.breathe((t - BEATS.absorbed) * LOOP_S) * BREATH_GAIN : 0;
    const fall = MOTION.fall(span(t, BEATS.release, IMPACT_T));
    const speed = MOTION.fallSpeed(span(t, BEATS.release, IMPACT_T));
    const size = Math.min(width * 0.19, height * 0.4) * (0.25 + 0.75 * form) * (1 + breath);
    const startY = height * 0.19;
    const contactY = horizon - MARK_TIP * size;
    return {
      x: centerX + Math.sin(t * TAU * 2) * 4 * unit * (1 - fall),
      y: startY + (contactY - startY) * fall,
      size,
      opacity: smoothstep(0.09, 0.13, t) * (1 - smoothstep(IMPACT_T - 0.004, IMPACT_T, t)),
      // The mark keeps its iconic proportions all the way down: speed reads
      // as light and echo, never as a stretched body.
      stretch: 1,
      squash: 1,
      fall,
      speed,
    };
  }

  function hydrogenAt(x: number, y: number, bond: number, tilt = 0): [Pt, Pt] {
    // The real H-O-H angle: 104.5 degrees, bisected downward, turned by tilt.
    return [
      { x: x + Math.cos(0.659 + tilt) * bond, y: y + Math.sin(0.659 + tilt) * bond },
      { x: x + Math.cos(2.482 + tilt) * bond, y: y + Math.sin(2.482 + tilt) * bond },
    ];
  }

  /** A bond, thick at the oxygen and fine at the hydrogen. */
  function bondLine(from: Pt, to: Pt, alpha: number): void {
    const mid = { x: (from.x + to.x) / 2, y: (from.y + to.y) / 2 };
    ctx.strokeStyle = rgba("air", 0.5 * alpha);
    ctx.lineWidth = 1.4;
    ctx.beginPath();
    ctx.moveTo(from.x, from.y);
    ctx.lineTo(mid.x, mid.y);
    ctx.stroke();
    ctx.strokeStyle = rgba("air", 0.32 * alpha);
    ctx.lineWidth = 0.7;
    ctx.beginPath();
    ctx.moveTo(mid.x, mid.y);
    ctx.lineTo(to.x, to.y);
    ctx.stroke();
  }

  function drawMolecule(x: number, y: number, scale: number, alpha: number, reach = 1, tilt = 0): void {
    if (alpha <= 0.004) return;
    const oxygen = 6.2 * unit * scale;
    const bond = 11.5 * unit * scale * reach;
    const [h1, h2] = hydrogenAt(x, y, bond, tilt);
    bondLine({ x, y }, h1, alpha);
    bondLine({ x, y }, h2, alpha);
    glow(x, y, oxygen * 4, GLOW_AIR, alpha * 0.45);
    ctx.beginPath();
    ctx.arc(x, y, oxygen, 0, TAU);
    ctx.fillStyle = rgba("core", 0.92 * alpha);
    ctx.fill();
    for (const atom of [h1, h2]) {
      ctx.beginPath();
      ctx.arc(atom.x, atom.y, oxygen * 0.6, 0, TAU);
      ctx.fillStyle = rgba("air", 0.9 * alpha);
      ctx.fill();
    }
  }

  /**
   * The neck between two atoms fusing: a lens of two quadratics whose bulge
   * relaxes from a quarter of the gap to nothing as the bond closes.
   */
  function drawNeck(a: Pt, b: Pt, close: number, alpha: number): void {
    const gap = Math.hypot(b.x - a.x, b.y - a.y);
    const bulge = gap * 0.25 * (1 - close);
    if (bulge < 0.5) return;
    const mid = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
    const nx = -(b.y - a.y) / (gap || 1);
    const ny = (b.x - a.x) / (gap || 1);
    ctx.beginPath();
    ctx.moveTo(a.x, a.y);
    ctx.quadraticCurveTo(mid.x + nx * bulge, mid.y + ny * bulge, b.x, b.y);
    ctx.quadraticCurveTo(mid.x - nx * bulge, mid.y - ny * bulge, a.x, a.y);
    ctx.fillStyle = rgba("air", 0.22 * alpha);
    ctx.fill();
  }

  /** Molecular mass into the goo buffer: the field the mark is cut from. */
  function paintGoo(t: number, anchor: Anchor, mask: number): void {
    if (!gooCtx || !gooGradient) return;
    gooCtx.setTransform(ratio, 0, 0, ratio, 0, 0);
    gooCtx.clearRect(0, 0, width, height);
    const spread = Math.min(width * 0.19, height * 0.4) * 0.22 * Math.pow(clamp(mask, 0, 1), 1.4);
    for (let index = 0; index < molecules.length; index += 1) {
      const at = moleculeAt(index, t, anchor);
      const core = 10 * unit * molecules[index].scale;
      const rx = core + spread;
      const ry = core * 0.85 + spread * 0.45;
      gooCtx.save();
      gooCtx.translate(at.x, at.y);
      gooCtx.scale(rx, ry);
      gooCtx.fillStyle = gooGradient;
      gooCtx.fillRect(-1, -1, 2, 2);
      gooCtx.restore();
    }
  }

  /** The atoms and the bonds between them, on the main canvas. */
  function drawAtoms(t: number, anchor: Anchor, alpha: number): void {
    if (alpha <= 0.004) return;
    for (let index = 0; index < molecules.length; index += 1) {
      const spec = molecules[index];
      const at = moleculeAt(index, t, anchor);
      const next = index < molecules.length - 1 ? moleculeAt(index + 1, t, anchor) : null;
      const reach = 1.6 - 0.6 * at.merge;
      // Each seed brightens into its halo on settle, staggered in the opening act.
      const born = 0.02 + index * 0.012;
      const condense = Math.min(1, MOTION.settle(span(t, born, born + 0.12)));
      drawMolecule(at.x, at.y, spec.scale * condense * (1 + 0.35 * at.merge), alpha, reach, spec.phase);
      if (!next) continue;
      const close = MOTION.close(span(t, BEATS.bond + index * 0.011, BEATS.bond + index * 0.011 + 0.0122));
      const [h1, h2] = hydrogenAt(
        next.x,
        next.y,
        11.5 * unit * molecules[index + 1].scale * (1.6 - 0.6 * next.merge),
        molecules[index + 1].phase,
      );
      const near = Math.hypot(h1.x - at.x, h1.y - at.y) < Math.hypot(h2.x - at.x, h2.y - at.y) ? h1 : h2;
      if (Math.hypot(near.x - at.x, near.y - at.y) < 40 * unit) {
        drawNeck(at, near, close, alpha);
        bondLine(at, near, alpha * (0.35 + 0.35 * close));
      }
    }
  }

  /** The mark's two faces under the artboard transform, flat or lit. */
  function paintMark(face: { outer: string | CanvasGradient; blade: string | CanvasGradient }, anchor: Anchor): void {
    const shape = iconPaths();
    const scale = anchor.size / 768;
    ctx.save();
    ctx.translate(anchor.x, anchor.y);
    ctx.scale(scale * anchor.squash, (scale * anchor.stretch) / anchor.squash);
    ctx.translate(-384, -384);
    if (shape) {
      ctx.fillStyle = face.outer;
      ctx.fill(shape.outer);
      ctx.fillStyle = face.blade;
      ctx.fill(shape.blade);
    } else {
      ctx.beginPath();
      ctx.moveTo(384, 40);
      ctx.bezierCurveTo(560, 300, 560, 520, 384, 700);
      ctx.bezierCurveTo(208, 520, 208, 300, 384, 40);
      ctx.closePath();
      ctx.fillStyle = face.outer;
      ctx.fill();
    }
    ctx.restore();
  }

  /** The lens: a dark back face, a lit front, one refraction band. */
  function drawLens(anchor: Anchor, outerAlpha: number, bladeAlpha: number): void {
    if (outerAlpha <= 0.004) return;
    // A fast fall leaves echoes: the same mark, uniformly scaled and lifted,
    // so the body itself is never deformed to suggest speed.
    if (anchor.speed > 0.05) {
      for (let echo = 3; echo >= 1; echo -= 1) {
        ctx.save();
        ctx.globalAlpha = outerAlpha * 0.045 * anchor.speed * (4 - echo);
        paintMark({ outer: MARK_LIGHT, blade: MARK_LIGHT }, {
          ...anchor,
          y: anchor.y - anchor.size * 0.24 * anchor.speed * echo,
          size: anchor.size * (1 - echo * 0.035),
        });
        ctx.restore();
      }
    }
    glow(anchor.x, anchor.y, anchor.size * 0.95, GLOW_BLUE, outerAlpha * 0.55);
    ctx.save();
    ctx.globalAlpha = outerAlpha * 0.55;
    paintMark({ outer: MARK_INK, blade: MARK_INK }, {
      ...anchor,
      size: anchor.size * 0.9,
      y: anchor.y - anchor.size * 0.03,
    });
    ctx.restore();

    ctx.save();
    ctx.globalAlpha = outerAlpha;
    paintMark({ outer: lensGradient ?? MARK_LIGHT, blade: rgba("core", 0.16) }, anchor);
    ctx.restore();

    ctx.save();
    ctx.globalAlpha = bladeAlpha;
    paintMark({ outer: rgba("core", 0), blade: MARK_INK }, anchor);
    ctx.restore();

    // One band of refracted light across the body: the drop bends what it holds.
    const shape = iconPaths();
    if (shape) {
      const scale = anchor.size / 768;
      ctx.save();
      ctx.translate(anchor.x, anchor.y);
      ctx.scale(scale * anchor.squash, (scale * anchor.stretch) / anchor.squash);
      ctx.translate(-384, -384);
      ctx.clip(shape.outer);
      ctx.fillStyle = rgba("light", 0.1 * outerAlpha);
      ctx.beginPath();
      ctx.ellipse(470, 330, 26, 150, -0.32, 0, TAU);
      ctx.fill();
      ctx.restore();
    }

    // One specular blade on the shoulder: a drop is a lens, not a flat shape.
    ctx.save();
    ctx.translate(anchor.x - anchor.size * 0.1, anchor.y - anchor.size * 0.16);
    ctx.rotate(-0.22);
    ctx.beginPath();
    ctx.ellipse(0, 0, anchor.size * 0.028, anchor.size * 0.11, 0, 0, TAU);
    ctx.fillStyle = rgba("light", 0.3 * outerAlpha);
    ctx.fill();
    ctx.restore();
  }

  /**
   * The assembly: the mark resolves out of molecular mass inside a goo mask,
   * belly to point, the blade a beat behind.
   */
  function drawReveal(anchor: Anchor, markAlpha: number, bladeAlpha: number): void {
    if (!shellCtx || markAlpha <= 0.004) return;
    const scale = anchor.size / 768;
    const top = anchor.y + (70 - 384) * scale;
    const bottom = anchor.y + (700 - 384) * scale;
    const wipe = (progress: number): number => bottom + (top - bottom) * progress;

    shellCtx.setTransform(ratio, 0, 0, ratio, 0, 0);
    shellCtx.clearRect(0, 0, width, height);
    shellCtx.save();
    shellCtx.translate(anchor.x, anchor.y);
    shellCtx.scale(scale * anchor.squash, (scale * anchor.stretch) / anchor.squash);
    shellCtx.translate(-384, -384);

    // The outer body, revealed belly to point.
    shellCtx.save();
    shellCtx.beginPath();
    shellCtx.rect(0, wipe(markAlpha), 768, 768);
    shellCtx.clip();
    shellCtx.fillStyle = shellGradient ?? MARK_LIGHT;
    const shape = iconPaths();
    if (shape) shellCtx.fill(shape.outer);
    shellCtx.restore();

    // The blade arrives 180ms later, as volume.
    if (bladeAlpha > 0.004) {
      shellCtx.save();
      shellCtx.beginPath();
      shellCtx.rect(0, wipe(bladeAlpha), 768, 768);
      shellCtx.clip();
      shellCtx.globalAlpha = bladeAlpha;
      shellCtx.fillStyle = MARK_INK;
      if (shape) shellCtx.fill(shape.blade);
      shellCtx.restore();
    }
    shellCtx.restore();

    // Mask by the molecular field: one draw, blurred and thresholded.
    shellCtx.save();
    shellCtx.globalCompositeOperation = "destination-in";
    if (typeof shellCtx.filter === "string") shellCtx.filter = "blur(8px) contrast(18)";
    shellCtx.drawImage(goo, 0, 0, width, height);
    shellCtx.restore();

    ctx.save();
    ctx.globalAlpha = clamp(markAlpha, 0, 1);
    ctx.drawImage(shell, 0, 0, width, height);
    ctx.restore();
  }

  /** The fall's light: a shaft to the water, a mirror, a focusing caustic. */
  function drawFallLight(anchor: Anchor): void {
    const tip = anchor.y + MARK_TIP * anchor.size;
    if (tip < horizon - 1 && anchor.opacity > 0.004) {
      const half = anchor.size * 0.22;
      ctx.save();
      ctx.beginPath();
      ctx.moveTo(anchor.x - half * 0.5, tip);
      ctx.lineTo(anchor.x + half * 0.5, tip);
      ctx.lineTo(anchor.x + half * 1.8, horizon);
      ctx.lineTo(anchor.x - half * 1.8, horizon);
      ctx.closePath();
      ctx.clip();
      ctx.globalAlpha = anchor.opacity;
      ctx.drawImage(shaftSprite(), anchor.x - half * 1.8, tip, half * 3.6, Math.max(1, horizon - tip));
      ctx.restore();

      // The mirror: compressed as the drop nears, gone at contact.
      const mirror = horizon + (horizon - anchor.y) * 0.45;
      const squash = clamp(1 - anchor.fall * 1.4, 0, 1);
      if (squash > 0.01) {
        ctx.save();
        ctx.globalAlpha = anchor.opacity * 0.1 * squash;
        paintMark({ outer: MARK_LIGHT, blade: MARK_INK }, {
          ...anchor,
          y: mirror,
          stretch: -0.55 * squash,
          squash: 1,
        });
        ctx.restore();
      }
    }

    // Light focuses through the falling body and blooms on contact.
    const focus = 1 - anchor.fall;
    glow(
      centerX,
      horizon,
      (34 + 120 * focus) * unit,
      GLOW_LIGHT,
      anchor.opacity * (0.12 + 0.4 * anchor.fall),
    );
    glow(centerX, horizon - 2, (10 + 26 * (1 - focus)) * unit, GLOW_LIGHT, anchor.opacity * anchor.fall * 0.5);
  }

  function drawDrop(t: number): void {
    const anchor = dropAnchor(t);
    const markAlpha = MOTION.skin(span(t, BEATS.meniscus, BEATS.mark));
    const bladeAlpha = MOTION.skin(span(t, BEATS.blade, BEATS.absorbed));
    const atomAlpha = (1 - 0.9 * markAlpha) * anchor.opacity;
    if (t < BEATS.absorbed + 0.02) {
      drawAtoms(t, anchor, atomAlpha);
      paintGoo(t, anchor, markAlpha);
      // The icon's pink field, as the glory the mark is born inside.
      glow(anchor.x, anchor.y, anchor.size * 0.82, GLOW_ROSE, 0.26 * markAlpha * anchor.opacity);
      drawReveal(anchor, markAlpha, bladeAlpha);
    } else {
      drawLens(anchor, anchor.opacity, anchor.opacity);
      drawFallLight(anchor);
    }
  }

  /** The air, drawn as atmosphere: three layers, each periodic in the loop. */
  function drawBackdrop(t: number): void {
    if (!sky) return;
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, width, horizon);
    const phase = t * TAU;
    glow(centerX + Math.sin(phase) * width * 0.18, height * 0.16, width * 0.3, GLOW_BLUE, 0.16);
    glow(centerX - Math.cos(phase) * width * 0.22, height * 0.28, width * 0.22, GLOW_ROSE, 0.08);

    for (const mote of vapour) {
      // A whole number of horizon-heights per loop keeps the seam exact, and
      // the envelope hides the wrap at both ends of the travel.
      const travelled = (mote.y - mote.rise * horizon * t) % horizon;
      const y = travelled < 0 ? travelled + horizon : travelled;
      const envelope = Math.sin(Math.PI * (y / horizon));
      const alpha = mote.alpha * envelope;
      if (alpha <= 0.004) continue;
      const x = mote.x + Math.sin(phase * mote.spin + mote.phase) * (5 + mote.layer * 7);
      glow(x, y, mote.r * (1.6 + mote.layer * 0.9), GLOW_AIR, alpha);
    }
  }

  function drawPool(): void {
    if (!pool || !waterline) return;
    ctx.fillStyle = pool;
    ctx.fillRect(0, horizon, width, height - horizon);
    ctx.fillStyle = waterline;
    ctx.fillRect(0, horizon - 1, width, 2);
  }

  /** Light focusing through the water: the icon's pink and cyan, barely there. */
  function drawCaustics(t: number): void {
    // Whole harmonics of the loop, so the last frame is the first.
    const phase = t * TAU;
    glow(centerX + Math.sin(phase) * width * 0.25, horizon + height * 0.12, width * 0.3, GLOW_BLUE, 0.3);
    glow(centerX - Math.cos(phase * 2) * width * 0.3, horizon + height * 0.2, width * 0.22, GLOW_ROSE, 0.18);
    glow(centerX + Math.cos(phase) * width * 0.15, horizon + height * 0.06, width * 0.18, GLOW_CYAN, 0.15);
    // Focused light on the water: three thin, drifting lines of shimmer.
    ctx.save();
    ctx.globalCompositeOperation = "lighter";
    for (let i = 0; i < 3; i += 1) {
      const y = horizon + (height - horizon) * (0.22 + i * 0.24);
      const line = phase * (1 + i) + i * 1.7;
      ctx.beginPath();
      for (let x = 0; x <= width; x += 16) {
        const wave = y + Math.sin(x * 0.012 + line) * (2 + i) + Math.sin(x * 0.003 - line * 0.6) * 3;
        if (x === 0) ctx.moveTo(x, wave);
        else ctx.lineTo(x, wave);
      }
      ctx.strokeStyle = i === 1 ? "rgba(244,148,190,0.07)" : "rgba(169,186,225,0.06)";
      ctx.lineWidth = 1;
      ctx.stroke();
    }
    ctx.restore();
  }

  /**
   * One crest of the train, as a ring or as a turn of the spiral, sampled point
   * by point along a radius that grows with the turn angle by one pitch per
   * revolution, then laid flat by the foreshortening.
   *
   * The radius is exact at every sample, so a crest is one continuous curve
   * rather than a chain of arcs that step at their joins. The alpha field is
   * read along the arc, and each turn hands the next its starting value over
   * the radial gap: the blend weight is the turn progress, so at the seam one
   * turn's last point is the next turn's first by construction. The crest is
   * stroked in alpha bands so the line carries the wave's weight, with the
   * light catching the near lip.
   */
  function drawCrest(
    base: number,
    amplitude: number,
    pitch: number,
    turn: number,
    shear: number,
    field: (r: number) => number,
    tone: number,
  ): void {
    const STEPS = 96;
    const drift = pitch / TAU;
    const seamFrom = field(base);
    const xs: number[] = [];
    const ys: number[] = [];
    const alphas: number[] = [];
    const lips: number[] = [];
    for (let i = 0; i <= STEPS; i += 1) {
      const theta = (i / STEPS) * TAU;
      const r = base + drift * theta;
      const phi = theta + turn;
      const near = 0.8 + 0.45 * Math.max(0, Math.sin(phi));
      const seam = seamFrom + (field(r) - seamFrom) * (theta / TAU);
      xs.push(centerX + Math.cos(phi) * r);
      ys.push(centerY + Math.sin(phi) * r * FORESHORTEN);
      alphas.push(clamp(amplitude * near * (1 - shear) + seam * shear, 0, 0.5));
      lips.push(Math.max(0, Math.sin(phi)));
    }

    ctx.save();
    ctx.lineCap = "round";
    // Six alpha bands: one stroke each, so the weight follows the wave.
    const BANDS = 6;
    const band = 0.5 / BANDS;
    const bands: number[][] = Array.from({ length: BANDS }, () => []);
    for (let i = 0; i < STEPS; i += 1) {
      const mean = (alphas[i] + alphas[i + 1]) / 2;
      if (mean <= 0.004) continue;
      bands[Math.min(BANDS - 1, Math.floor(mean / band))].push(i);
    }
    for (let b = 0; b < BANDS; b += 1) {
      const indices = bands[b];
      if (indices.length === 0) continue;
      const alpha = (b + 0.5) * band;
      const r = base + drift * ((indices[0] + 0.5) / STEPS) * TAU;
      const taper = clamp((maxR * ARM_INNER) / Math.max(1, r), 0.25, 1);
      // One subpath per run of kept samples: the stroke never bridges a gap.
      const trace = (keep: (i: number) => boolean): boolean => {
        let drawn = false;
        let open = false;
        ctx.beginPath();
        for (const i of indices) {
          if (!keep(i)) {
            open = false;
            continue;
          }
          if (!open) ctx.moveTo(xs[i], ys[i]);
          ctx.lineTo(xs[i + 1], ys[i + 1]);
          open = true;
          drawn = true;
        }
        return drawn;
      };
      if (trace(() => true)) {
        ctx.strokeStyle = rgba(tone === 1 ? "rose" : "air", alpha * 1.15);
        ctx.lineWidth = Math.max(0.7, 3.1 * taper * (0.35 + alpha * 2.2));
        ctx.stroke();
      }
      // The near lip: the same band, half as fine, where the light lands.
      if (trace((i) => lips[i] > 0.2)) {
        ctx.strokeStyle = rgba("light", alpha * 1.5);
        ctx.lineWidth = Math.max(0.6, 1.5 * taper * (0.4 + alpha * 2));
        ctx.stroke();
      }
    }
    ctx.restore();
  }

  /** Every ring of the trains, and the shear that turns them into the arm. */
  function drawCrests(t: number): void {
    const shear = MOTION.shear(span(t, BEATS.shear, BEATS.join));
    const pitch = joinPitch(armSpacing, shear);
    const turn = spinAngle(t);
    const seam = smoothstep(0, 0.02, t) * (1 - smoothstep(0.96, 0.995, t));
    // The alpha field is a function of radius, so adjacent turns agree where
    // they meet: at the join the seam is continuous by construction.
    const field = (r: number): number => 0.42 * Math.exp(-r / (0.62 * maxR));

    if (shear <= 0.001) {
      // The plain water: each ring on its own, brightest on the near side.
      for (const crest of crests) {
        if (crest.age <= 0) continue;
        const r = crestRadius(crest.age, crest.target);
        const amplitude =
          crestAmplitude(crest.tone === 1 ? 0.5 : 0.9, maxR * 0.2, r, crest.age, crest.tau) * seam;
        if (amplitude <= 0.004) continue;
        const rotation = crest.drift;
        ctx.beginPath();
        ctx.ellipse(centerX, centerY, r, r * FORESHORTEN, rotation, 0, TAU);
        ctx.strokeStyle = rgba(crest.tone === 1 ? "rose" : "air", Math.min(0.45, amplitude));
        ctx.lineWidth = Math.max(0.5, 1.3 * (maxR * 0.2) / Math.max(1, r));
        ctx.stroke();
        ctx.beginPath();
        ctx.ellipse(centerX, centerY, r, r * FORESHORTEN, rotation, 0, Math.PI);
        ctx.strokeStyle = rgba("light", Math.min(0.4, amplitude * 1.3));
        ctx.lineWidth = Math.max(0.6, 1.8 * (maxR * 0.2) / Math.max(1, r));
        ctx.stroke();
      }
      return;
    }

    // The gravity train relaxes onto one even grid: the arm's own spacing.
    // Ranks come from one sorted pass instead of a scan per crest.
    const gravity = crests
      .filter((crest) => crest.tone === 0 && crest.age > 0)
      .map((crest) => crest.target)
      .sort((a, b) => a - b);
    const rank = new Map<number, number>();
    gravity.forEach((target, index) => {
      if (!rank.has(target)) rank.set(target, index);
    });

    // The shear: each ring relaxes onto the grid and winds out by the pitch.
    for (const crest of crests) {
      if (crest.age <= 0) continue;
      const natural = crestRadius(crest.age, crest.target);
      const index = crest.tone === 0 ? (rank.get(crest.target) ?? 0) : 0;
      const grid = crest.tone === 0 ? maxR * ARM_INNER + index * armSpacing : natural;
      const base = natural + (grid - natural) * shear;
      // The fade to the seam is applied once, inside the sampler: a ring keeps
      // its own height, the join carries the arc-length field.
      const amplitude = crestAmplitude(crest.tone === 1 ? 0.5 : 0.9, maxR * 0.2, base, crest.age, crest.tau) * seam;
      drawCrest(base, amplitude, pitch, turn, shear, field, crest.tone);
    }
  }

  /** The arm's beads, the two echo arms, and the registries' names. */
  function drawNetwork(t: number): void {
    const turn = spinAngle(t);
    const seam = smoothstep(0, 0.02, t) * (1 - smoothstep(0.94, 0.99, t));
    if (seam <= 0.004) return;

    const travel = armPulse >= 0 ? clamp(armPulse / 1.6, 0, 1) : -1;
    for (const arm of [0, TAU / 3, -TAU / 3]) {
      const dim = arm === 0 ? 1 : 0.2;
      for (let bead = 0; bead < beads.length; bead += 1) {
        const group = Math.floor(bead / 6);
        const alpha = smoothstep(BEATS.spin - 0.01 + group * 0.0065, BEATS.spin + group * 0.0065 + 0.012, t);
        if (alpha <= 0.004) continue;
        const at = beadAt(bead, turn, arm);
        const ring = ringOf(bead);
        const bright =
          arm === 0 && travel >= 0 ? 1 + 0.4 * Math.exp(-Math.pow((bead / beads.length - travel) * 12, 2)) : 1;
        const pulse = 0.55 + 0.45 * Math.sin(t * TAU * 6 + bead * 1.7);
        const tone = ring === 0 ? "core" : "air";
        glow(at.x, at.y, (ring === 0 ? 7 : 5) * unit, GLOW_AIR, alpha * dim * 0.4 * bright);
        ctx.beginPath();
        ctx.ellipse(at.x, at.y, (ring === 0 ? 1.7 : 1.4) * unit, (ring === 0 ? 1.4 : 1.1) * unit, turn, 0, TAU);
        ctx.fillStyle = rgba(tone, alpha * dim * pulse * 0.9 * bright);
        ctx.fill();
      }
    }

    // The links between registries: the ledger's own topology, faint.
    for (const [ring, inner, outer] of BONDS) {
      const alpha = smoothstep(BEATS.spin + 0.02, BEATS.spin + 0.05, t) * seam;
      if (alpha <= 0.004) continue;
      const a = beadAt(RING_START[ring] + inner, turn);
      const b = beadAt(RING_START[ring + 1] + outer, turn);
      ctx.strokeStyle = rgba("air", 0.12 * alpha);
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
    }

    // Each registry names itself, but only when the stage is wide enough that
    // the three labels cannot collide.
    const label = smoothstep(0.796, 0.82, t) * (1 - smoothstep(0.9, 0.96, t));
    if (unit > 0.68 && label > 0.004) {
      for (const ring of RINGS) {
        const x = centerX - maxR * ring.radius;
        ctx.strokeStyle = rgba("label", 0.5 * label);
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(x - 5, centerY);
        ctx.lineTo(x - 1, centerY);
        ctx.stroke();
        ctx.font = `${Math.round(8 * unit)}px ${MONO}`;
        ctx.textAlign = "right";
        ctx.fillStyle = rgba("label", 0.8 * label);
        ctx.fillText(ring.label, x - 8, centerY + 3);
      }
    }
  }

  /** The impact: crater, crown, jet, and drops. All cut from the drop's size. */
  function drawImpact(): void {
    if (impactAge < 0) return;
    const age = impactAge;
    const size = impactSize;

    // The contact frame: one flat ellipse, one frame, then the water answers.
    if (age < 1 / 60) {
      ctx.beginPath();
      ctx.ellipse(centerX, horizon, size * 0.48, 1.5, 0, 0, TAU);
      ctx.fillStyle = rgba("light", 0.9);
      ctx.fill();
    }

    // The crater: the surface gives, then closes.
    if (age < 0.5) {
      const open = age < 0.18 ? MOTION.lift(age / 0.18) : 1 - MOTION.shear((age - 0.18) / 0.32);
      const depth = Math.max(0, open) * size * 0.18;
      const rim = size * (0.32 + 0.28 * Math.min(1, age / 0.24));
      ctx.beginPath();
      ctx.ellipse(centerX, horizon + depth * 0.45, rim, rim * FORESHORTEN, 0, 0, TAU);
      ctx.fillStyle = `rgba(5,6,14,${0.4 * (1 - age / 0.5)})`;
      ctx.fill();
      ctx.beginPath();
      ctx.ellipse(centerX, horizon + depth * 0.45, rim, rim * FORESHORTEN, 0, 0, Math.PI);
      ctx.strokeStyle = rgba("air", 0.35 * (1 - age / 0.5));
      ctx.lineWidth = 1.5;
      ctx.stroke();
    }

    // The crown: one continuous near lip, fourteen irregular lobes.
    if (age < 0.42) {
      const k = age / 0.42;
      const up = k < 0.5 ? MOTION.lift(k / 0.5) : 1 - MOTION.shear((k - 0.5) / 0.5);
      const rise = Math.max(0, up) * size * 0.55;
      const rim = size * (0.34 + 0.42 * Math.min(1, age / 0.22));
      const flat = rim * FORESHORTEN;
      const STEPS = 32;
      const top: Pt[] = [];
      const base: Pt[] = [];
      for (let i = 0; i <= STEPS; i += 1) {
        const theta = (i / STEPS) * Math.PI;
        const lobe = crown[Math.floor((i / STEPS) * crown.length) % crown.length] ?? 1;
        base.push({ x: centerX + Math.cos(theta) * rim, y: horizon + Math.sin(theta) * flat });
        top.push({
          x: centerX + Math.cos(theta) * rim * 0.94,
          y: horizon + Math.sin(theta) * flat * 0.94 - rise * lobe,
        });
      }
      ctx.beginPath();
      base.forEach((at, i) => (i === 0 ? ctx.moveTo(at.x, at.y) : ctx.lineTo(at.x, at.y)));
      for (let i = top.length - 1; i >= 0; i -= 1) ctx.lineTo(top[i].x, top[i].y);
      ctx.closePath();
      ctx.fillStyle = `rgba(236,241,251,${0.07 * (1 - k)})`;
      ctx.fill();
      ctx.beginPath();
      top.forEach((at, i) => (i === 0 ? ctx.moveTo(at.x, at.y) : ctx.lineTo(at.x, at.y)));
      ctx.strokeStyle = rgba("light", 0.38 * (1 - k));
      ctx.lineWidth = 1.2;
      ctx.stroke();
    }

    // The Worthington jet: a column, a pinch, a bead that hangs, then falls.
    const jet = age - 0.21;
    if (jet > 0 && jet < 0.52) {
      const rise = MOTION.lift(clamp(jet / 0.13, 0, 1)) * size * 0.3;
      const pinch = clamp((jet - 0.06) / 0.07, 0, 1);
      const topY = horizon - rise;
      ctx.beginPath();
      ctx.moveTo(centerX - size * 0.05 * (1 - pinch), horizon);
      ctx.quadraticCurveTo(centerX - size * 0.03, horizon - rise * 0.5, centerX, topY);
      ctx.quadraticCurveTo(centerX + size * 0.03, horizon - rise * 0.5, centerX + size * 0.05 * (1 - pinch), horizon);
      ctx.strokeStyle = rgba("light", 0.32 * (1 - clamp(jet / 0.52, 0, 1)));
      ctx.lineWidth = 1.4;
      ctx.stroke();
      if (pinch >= 1) {
        const hang = Math.max(0, jet - 0.13);
        const beadY = topY - 4 + hang * hang * GRAVITY * 0.5 * 0.02;
        ctx.beginPath();
        ctx.arc(centerX, beadY, Math.max(1, size * 0.06), 0, TAU);
        ctx.fillStyle = rgba("light", 0.6 * (1 - clamp(jet / 0.52, 0, 1)));
        ctx.fill();
      }
    }

    for (const particle of splash) {
      const life = 1 - particle.age / particle.life;
      if (life <= 0) continue;
      const angle = Math.atan2(particle.vy, particle.vx);
      ctx.save();
      ctx.translate(particle.x, particle.y);
      ctx.rotate(angle);
      ctx.beginPath();
      ctx.moveTo(particle.r * 2.4, 0);
      ctx.quadraticCurveTo(0, particle.r, -particle.r * 1.2, 0);
      ctx.quadraticCurveTo(0, -particle.r, particle.r * 2.4, 0);
      ctx.fillStyle = particle.tone > 0.82 ? rgba("rose", 0.7 * life) : rgba("light", 0.8 * life);
      ctx.fill();
      ctx.restore();
    }

    // The foam ring where the drop entered the water.
    if (age < 0.5) {
      const foam = age / 0.5;
      ctx.beginPath();
      ctx.ellipse(centerX, horizon, (8 + foam * 30) * unit, (8 + foam * 30) * unit * FORESHORTEN, 0, 0, TAU);
      ctx.strokeStyle = rgba("light", 0.5 * (1 - foam));
      ctx.stroke();
    }
  }

  /** Mist rising out of the pool, each wisp half-remembering a molecule. */
  function drawMist(t: number): void {
    const seam = smoothstep(0, 0.02, t) * (1 - smoothstep(0.96, 0.995, t));
    for (const mist of mists) {
      const life = mist.age / mist.life;
      if (life >= 1) continue;
      const alpha = Math.sin(life * Math.PI) * 0.35 * seam;
      if (alpha <= 0.004) continue;
      glow(mist.x, mist.y, mist.r * 4, GLOW_AIR, alpha * 0.5);
      ctx.fillStyle = rgba("air", alpha);
      ctx.beginPath();
      ctx.arc(mist.x, mist.y, mist.r, 0, TAU);
      ctx.fill();
      // The wisp reassembles into the molecule it fell from.
      const formed = smoothstep(0.55, 0.9, life);
      if (formed > 0.01) {
        const scale = 0.5 + formed * 0.5;
        drawMolecule(mist.x, mist.y, scale, alpha * formed * 1.4, 1.4);
      }
    }
  }

  function drawFlash(): void {
    if (impactAge < 0 || impactAge > 0.4) return;
    glow(centerX, horizon, 90 * unit, GLOW_LIGHT, (1 - impactAge / 0.4) * 0.7);
  }

  function draw(): void {
    const t = (clock % LOOP_MS) / LOOP_MS;
    ctx.clearRect(0, 0, width, height);
    drawBackdrop(t);
    drawPool();
    drawCaustics(t);
    drawCrests(t);
    drawNetwork(t);
    drawDrop(t);
    drawImpact();
    drawMist(t);
    drawFlash();
    if (vignetteSprite) {
      ctx.drawImage(vignetteSprite, 0, 0, width, height);
    } else if (vignette) {
      ctx.fillStyle = vignette;
      ctx.fillRect(0, 0, width, height);
    }
  }

  /** The water answers: crater, crown, jet, drops, and two ripple trains. */
  function burst(seed: number): void {
    impactAge = 0;
    const source = mulberry(seed * 7919 + 17);
    const power = Math.min(width, height * 1.5) * 0.5;
    impactSize = dropAnchor(IMPACT_T).size;
    splash = [];
    const count = 18 + Math.floor(source() * 7);
    const heaviest = 3.4 * unit;
    for (let i = 0; i < count; i += 1) {
      // Mass follows a power law: a few heavy drops, many fine ones.
      const mass = 0.12 + source() * 0.88;
      const r = clamp(0.9 * Math.pow(mass, -0.5), 0.8, heaviest);
      const angle = -Math.PI * (0.1 + source() * 0.8);
      const speed = power * (0.22 + 0.5 * (r / heaviest)) * (0.7 + source() * 0.5);
      splash.push({
        x: centerX + (source() - 0.5) * 12,
        y: horizon,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed,
        r,
        age: 0,
        life: 0.6 + source() * 0.8,
        tone: source(),
      });
    }
    crown = Array.from({ length: 14 }, () => 0.72 + source() * 0.46);
    crests = [];
    for (let i = 0; i < ARM_RINGS; i += 1) {
      // Inner rings are born later: the train is one wave, not five.
      crests.push({
        age: -(ARM_RINGS - 1 - i) * 0.16,
        target: maxR * (ARM_INNER + i * ((ARM_OUTER - ARM_INNER) / (ARM_RINGS - 1))),
        tau: 4.2,
        tone: 0,
        drift: source() * TAU,
      });
    }
    for (let i = 0; i < 5; i += 1) {
      crests.push({
        age: -i * 0.11,
        target: maxR * (0.34 + i * 0.07),
        tau: 0.9,
        tone: 1,
        drift: source() * TAU,
      });
    }
  }

  /** A block arrives: one bead of light runs the arm, no reset. */
  function pulse(): void {
    if (!running) return;
    armPulse = 0;
  }

  function spawnMist(): Mist {
    return {
      x: centerX + (random() - 0.5) * maxR * 1.6,
      y: horizon + 2 + random() * 12,
      vy: 18 + random() * 26,
      drift: random() * 6,
      age: 0,
      life: 2.6 + random() * 2.2,
      r: 0.5 + random() * 1.1,
      seed: random(),
    };
  }

  function simulate(dt: number): void {
    const index = Math.floor(clock / LOOP_MS);
    const t = (clock % LOOP_MS) / LOOP_MS;
    if (index !== cycle) {
      cycle = index;
      previousT = 0;
      impactAge = -1;
      splash = [];
      crests = [];
      // Nothing outlives the cycle: the seam is a matched frame, not a cut.
      mists = [];
      armPulse = -1;
      random = mulberry(cycle * 31 + 7);
    }
    if (previousT < IMPACT_T && t >= IMPACT_T) burst(index);
    previousT = t;

    if (impactAge >= 0) impactAge += dt;
    for (const particle of splash) {
      particle.age += dt;
      particle.vy += GRAVITY * unit * dt;
      particle.x += particle.vx * dt;
      particle.y += particle.vy * dt;
    }
    splash = splash.filter((particle) => particle.age < particle.life && particle.y < height + 8);
    for (const crest of crests) crest.age += dt;
    crests = crests.filter((crest) => crest.age < 7);
    if (armPulse >= 0) {
      armPulse += dt;
      if (armPulse > 1.6) armPulse = -1;
    }

    if (t > 0.52 && t < 0.92) {
      mistClock += dt;
      if (mistClock > 0.09) {
        mistClock = 0;
        mists.push(spawnMist());
      }
    }
    for (const mist of mists) {
      mist.age += dt;
      mist.y -= mist.vy * dt;
      mist.x += Math.sin(mist.age * 1.6 + mist.drift) * 4 * dt;
    }
    mists = mists.filter((mist) => mist.age < mist.life);
  }

  function tick(now: number): void {
    if (!running) return;
    const delta = Math.min(now - last, 64) || 16;
    last = now;
    clock += delta;
    simulate(delta / 1000);
    draw();
    frame = requestAnimationFrame(tick);
  }

  function start(): void {
    if (running) return;
    running = true;
    last = performance.now();
    frame = requestAnimationFrame(tick);
  }

  function stop(): void {
    running = false;
    cancelAnimationFrame(frame);
  }

  const onBlock = (): void => pulse();
  const onVisibility = (): void => {
    if (document.hidden) stop();
    else if (visible) start();
  };
  // Resizing inside the observer callback changes layout while the observer
  // is still delivering, which browsers report as "undelivered notifications"
  // and some hosts surface as a crash: the work moves to the next frame.
  let resizeQueued = false;
  const onResize = (): void => {
    if (resizeQueued) return;
    resizeQueued = true;
    requestAnimationFrame(() => {
      resizeQueued = false;
      measure();
    });
  };

  let visible = true;
  const intersection =
    typeof IntersectionObserver === "function"
      ? new IntersectionObserver((entries) => {
          visible = entries.some((entry) => entry.isIntersecting);
          if (visible && !document.hidden) start();
          else stop();
        })
      : null;
  intersection?.observe(stage);

  const observer = typeof ResizeObserver === "function" ? new ResizeObserver(onResize) : null;
  if (observer) observer.observe(stage);
  else window.addEventListener("resize", onResize);

  window.addEventListener("drypt:block", onBlock);
  document.addEventListener("visibilitychange", onVisibility);

  measure();
  start();

  return () => {
    stop();
    observer?.disconnect();
    intersection?.disconnect();
    if (!observer) window.removeEventListener("resize", onResize);
    window.removeEventListener("drypt:block", onBlock);
    document.removeEventListener("visibilitychange", onVisibility);
  };
}

function svgNode<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attributes: Record<string, string | number> = {},
): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag) as SVGElementTagNameMap[K];
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, String(value));
  return node;
}

function svgText(
  x: number,
  y: number,
  content: string,
  anchor: string,
  size: number,
  fill: string,
): SVGTextElement {
  const node = svgNode("text", {
    x,
    y,
    "text-anchor": anchor,
    fill,
    "font-family": MONO,
    "font-size": size,
    "letter-spacing": "0.04em",
  });
  node.textContent = content;
  return node;
}

/** The reduced-motion view: the same descent and registries, labelled, still. */
function staticCycle(): SVGSVGElement {
  const svg = svgNode("svg", {
    viewBox: "0 0 360 240",
    class: "droplet-svg",
    "aria-hidden": "true",
  });

  const defs = svgNode("defs");
  const poolGradient = svgNode("linearGradient", { id: "dryp-pool", x1: 0, y1: 0, x2: 0, y2: 1 });
  poolGradient.append(
    svgNode("stop", { offset: "0", "stop-color": "#0b1428" }),
    svgNode("stop", { offset: "1", "stop-color": "#05060e" }),
  );
  const airGradient = svgNode("linearGradient", { id: "dryp-air", x1: 0, y1: 0, x2: 0, y2: 1 });
  airGradient.append(
    svgNode("stop", { offset: "0", "stop-color": "#05040c" }),
    svgNode("stop", { offset: "1", "stop-color": "#0b1226" }),
  );
  defs.append(poolGradient, airGradient);
  svg.append(defs);

  svg.append(
    svgNode("rect", { x: 0, y: 0, width: 360, height: 150, fill: "url(#dryp-air)" }),
    svgNode("rect", { x: 0, y: 150, width: 360, height: 90, fill: "url(#dryp-pool)" }),
    svgNode("rect", { x: 0, y: 149.5, width: 360, height: 1, fill: "rgba(236,231,217,0.35)" }),
  );

  // The descent: a dashed fall line with each stratum named on the right.
  svg.append(
    svgNode("line", {
      x1: 180,
      y1: 76,
      x2: 180,
      y2: 146,
      stroke: "rgba(169,186,225,0.22)",
      "stroke-dasharray": "2 5",
    }),
  );
  PHASES.forEach((phase, index) => {
    svg.append(svgText(334, 22 + index * 24, phase.name, "end", 7.5, "rgba(141,138,162,0.9)"));
  });

  // The mark, mid-fall: the official paths in a 768-unit artboard, scaled down.
  const glory = svgNode("radialGradient", { id: "dryp-glory" });
  glory.append(
    svgNode("stop", { offset: "0", "stop-color": MARK_PINK, "stop-opacity": "0.30" }),
    svgNode("stop", { offset: "0.55", "stop-color": MARK_PINK, "stop-opacity": "0.12" }),
    svgNode("stop", { offset: "1", "stop-color": MARK_PINK, "stop-opacity": "0" }),
  );
  defs.append(glory);
  svg.append(svgNode("circle", { cx: 180, cy: 54, r: 26, fill: "url(#dryp-glory)" }));

  const mark = svgNode("g", { transform: "translate(162.7 36.7) scale(0.045)" });
  mark.append(
    svgNode("path", { d: MARK_BLADE, fill: MARK_INK }),
    svgNode("path", { d: MARK_DROPLET, fill: MARK_LIGHT }),
  );
  svg.append(mark);

  // Two bonded molecules above it.
  for (const [x, y, scale] of [
    [130, 34, 1],
    [232, 26, 0.8],
  ] as const) {
    const oxygen = 5 * scale;
    const bond = 10 * scale;
    const h1 = { x: x + Math.cos(0.659) * bond, y: y + Math.sin(0.659) * bond };
    const h2 = { x: x + Math.cos(2.482) * bond, y: y + Math.sin(2.482) * bond };
    svg.append(
      svgNode("path", {
        d: `M${h1.x},${h1.y} L${x},${y} L${h2.x},${h2.y}`,
        stroke: "rgba(169,186,225,0.4)",
        fill: "none",
      }),
      svgNode("circle", { cx: x, cy: y, r: oxygen, fill: "rgba(236,231,217,0.9)" }),
      svgNode("circle", { cx: h1.x, cy: h1.y, r: oxygen * 0.5, fill: "rgba(169,186,225,0.9)" }),
      svgNode("circle", { cx: h2.x, cy: h2.y, r: oxygen * 0.5, fill: "rgba(169,186,225,0.9)" }),
    );
  }

  // The crown at the waterline: irregular, not a comb.
  const crown = svgNode("g", { stroke: "rgba(236,241,251,0.3)", fill: "none" });
  for (let i = 0; i <= 10; i += 1) {
    const theta = Math.PI + (i / 10) * Math.PI;
    const x = 180 + Math.cos(theta) * 20;
    const y = 150 + Math.sin(theta) * 20 * FORESHORTEN;
    const height = 6 + 5 * Math.sin((i / 10) * Math.PI) * (0.7 + 0.3 * Math.sin(i * 2.1));
    crown.append(svgNode("line", { x1: x, y1: y, x2: x, y2: y - height }));
  }
  svg.append(crown);

  // The registries as one arm: the spiral the rings shear into.
  const arm: string[] = [];
  const beads: Pt[] = [];
  const inner = 34;
  const spacing = 13;
  const drift = spacing / TAU;
  for (let i = 0; i <= 160; i += 1) {
    const theta = (i / 160) * 2.5 * TAU;
    const r = inner + drift * theta;
    const at = { x: 180 + Math.cos(theta) * r, y: 191 + Math.sin(theta) * r * FORESHORTEN };
    arm.push(`${at.x.toFixed(1)},${at.y.toFixed(1)}`);
    if (i % 7 === 0) beads.push(at);
  }
  svg.append(
    svgNode("polyline", {
      points: arm.join(" "),
      fill: "none",
      stroke: "rgba(169,186,225,0.26)",
      "stroke-width": 1,
    }),
  );
  beads.slice(0, 48).forEach((at, index) => {
    svg.append(
      svgNode("circle", {
        cx: at.x,
        cy: at.y,
        r: index < 10 ? 1.3 : 1,
        fill: index < 10 ? "rgba(236,231,217,0.8)" : "rgba(169,186,225,0.6)",
      }),
    );
  });

  // One legend row above the waterline, clear of the arm it names.
  const legend = [
    { x: 12, label: "notes", fill: "rgba(236,231,217,0.8)" },
    { x: 48, label: "nullifiers", fill: "rgba(169,186,225,0.6)" },
    { x: 104, label: "assets · issuers", fill: "rgba(169,186,225,0.6)" },
  ];
  for (const item of legend) {
    svg.append(
      svgNode("circle", { cx: item.x - 5, cy: 138.5, r: 1.3, fill: item.fill }),
      svgText(item.x, 141, item.label, "start", 7, "rgba(141,138,162,0.9)"),
    );
  }

  // Mist rising back to the top: the cycle closes.
  for (let i = 0; i < 9; i += 1) {
    svg.append(
      svgNode("circle", {
        cx: 72 + i * 26,
        cy: 138 - i * 8,
        r: 0.9,
        fill: `rgba(169,186,225,${0.12 + i * 0.02})`,
      }),
    );
  }

  return svg;
}
