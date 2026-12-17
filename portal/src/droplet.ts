/**
 * The drypt network as the life cycle of water.
 *
 * One 18-second loop in four acts, drawn from the icon's own silhouette:
 *
 *   0.00  vapour        three H2O molecules drift and bond
 *   0.20  precipitation the bonds gather into the mark-shaped drop
 *   0.36  seep          the drop stretches and falls to the waterline
 *   0.47  aquifer       a crown splash, then rings that become the network
 *   0.60  spring        registry rings turn, pulses travel, mist rises back
 *
 * The scene is a canvas because it is water, not a diagram: gradients,
 * additive caustics, a splash that obeys gravity. It is deterministic in the
 * loop clock (particles are seeded per cycle), caps device pixel ratio at 2,
 * pauses while hidden or off screen, and yields to a static labelled SVG
 * under `prefers-reduced-motion`.
 */

import { dropletMark, MARK_BLADE, MARK_DROPLET, MARK_INK, MARK_LIGHT } from "./mark.ts";
import { el } from "./ui.ts";

const SVG_NS = "http://www.w3.org/2000/svg";
const TAU = Math.PI * 2;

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

const LOOP_MS = 18_000;
/** Where the pool surface sits, as a fraction of the stage height. */
const HORIZON = 0.64;
/** A water plane seen at an angle: rings are ellipses this flat. */
const FORESHORTEN = 0.32;
const GRAVITY = 900;
/** The drop touches the waterline here, in loop fraction. */
const IMPACT_T = 0.47;

const MONO = "ui-monospace, SFMono-Regular, Menlo, monospace";

function clamp(value: number, low: number, high: number): number {
  return Math.min(high, Math.max(low, value));
}

/** 0 before a, 1 after b, smooth between. */
function smoothstep(a: number, b: number, x: number): number {
  const t = clamp((x - a) / (b - a || 1), 0, 1);
  return t * t * (3 - 2 * t);
}

function easeOutCubic(t: number): number {
  return 1 - Math.pow(1 - t, 3);
}

function easeInCubic(t: number): number {
  return t * t * t;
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

/** A stable value in [0, 1) for an index: pulses and connector phases. */
function hash01(n: number): number {
  const x = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return x - Math.floor(x);
}

type Splash = { x: number; y: number; vx: number; vy: number; r: number; age: number; life: number; tone: number };
type Ripple = { age: number; target: number; tone: number };
type Mist = { x: number; y: number; vy: number; drift: number; age: number; life: number; r: number };
type Mote = { x: number; y: number; r: number; speed: number; phase: number; alpha: number };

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
    "The drypt network as the life cycle of water: molecules bond into a droplet shaped like the drypt mark, it falls into a pool, and the rings of the splash spread into the notes, nullifiers, and assets and issuers registries while mist rises back to the top",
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
  let mistClock = 0;

  let splash: Splash[] = [];
  let ripples: Ripple[] = [];
  let mists: Mist[] = [];
  let motes: Mote[] = [];

  let sky: CanvasGradient | null = null;
  let pool: CanvasGradient | null = null;
  let waterline: CanvasGradient | null = null;
  let vignette: CanvasGradient | null = null;

  type MarkPaths = { outer: Path2D; blade: Path2D };
  let paths: MarkPaths | null | undefined;

  const glows = new Map<string, HTMLCanvasElement>();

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

  function measure(): void {
    const next = stage.clientWidth;
    // Height is derived from width, so a width that has not moved needs no work.
    if (next === width && canvas.width > 0) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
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

    seedMotes();
    draw();
  }

  function seedMotes(): void {
    const random = mulberry(9);
    motes = Array.from({ length: 26 }, () => ({
      x: random() * width,
      y: random() * horizon,
      r: 0.4 + random() * 1.1,
      speed: 2 + random() * 6,
      phase: random() * TAU,
      alpha: 0.08 + random() * 0.18,
    }));
  }

  function nodeAt(ring: number, node: number, turn: number): { x: number; y: number } {
    const spec = RINGS[ring];
    const rx = maxR * spec.radius;
    const angle = (node / spec.nodes) * TAU + turn * (1 + spec.radius);
    return { x: centerX + Math.cos(angle) * rx, y: centerY + Math.sin(angle) * rx * FORESHORTEN };
  }

  /** The drop's place, size and opacity at a loop fraction. */
  function dropAnchor(t: number): { x: number; y: number; size: number; opacity: number; stretch: number; fall: number } {
    const grow = smoothstep(0.2, 0.35, t);
    const fall = smoothstep(0.36, IMPACT_T, t);
    // Gone by the time the water answers: the splash, not a lingering drop,
    // is what impact looks like.
    const opacity = smoothstep(0.19, 0.26, t) * (1 - smoothstep(0.45, 0.472, t));
    const size = Math.min(width * 0.19, height * 0.4) * (0.25 + 0.75 * easeOutCubic(grow));
    const startY = height * 0.19;
    const y = startY + (horizon - startY) * easeInCubic(fall);
    const x = centerX + Math.sin(t * TAU * 1.5) * 4 * unit * (1 - fall);
    return { x, y, size, opacity, stretch: 1 + 0.3 * fall, fall };
  }

  /** The official mark at a point, with a fallback teardrop when Path2D is absent. */
  function drawMark(x: number, y: number, size: number, stretch: number, alpha: number): void {
    if (alpha <= 0.004) return;
    const shape = iconPaths();
    ctx.save();
    ctx.translate(x, y);
    ctx.scale(size / 768, (size * stretch) / 768);
    ctx.translate(-384, -384);
    ctx.globalAlpha = clamp(alpha, 0, 1);
    if (shape) {
      ctx.fillStyle = MARK_LIGHT;
      ctx.fill(shape.outer);
      ctx.fillStyle = MARK_INK;
      ctx.fill(shape.blade);
    } else {
      ctx.beginPath();
      ctx.moveTo(384, 40);
      ctx.bezierCurveTo(560, 300, 560, 520, 384, 700);
      ctx.bezierCurveTo(208, 520, 208, 300, 384, 40);
      ctx.closePath();
      ctx.fillStyle = MARK_LIGHT;
      ctx.fill();
    }
    ctx.restore();
  }

  function drawDrop(x: number, y: number, size: number, stretch: number, alpha: number): void {
    glow(x, y, size * 0.95, "rgba(107,132,189,0.5)", alpha * 0.65);
    drawMark(x, y, size, stretch, alpha);
    // One specular blade on the shoulder: a drop is a lens, not a flat shape.
    ctx.save();
    ctx.translate(x - size * 0.1, y - size * 0.16);
    ctx.rotate(-0.22);
    ctx.beginPath();
    ctx.ellipse(0, 0, size * 0.028, size * 0.11, 0, 0, TAU);
    ctx.fillStyle = `rgba(236,241,251,${0.3 * alpha})`;
    ctx.fill();
    ctx.restore();
  }

  function drawMolecule(x: number, y: number, scale: number, alpha: number, reach = 1): void {
    if (alpha <= 0.004) return;
    const oxygen = 6.2 * unit * scale;
    const bond = 11.5 * unit * scale * reach;
    // The real H-O-H angle: 104.5 degrees, bisected downward.
    const h1 = { x: x + Math.cos(0.659) * bond, y: y + Math.sin(0.659) * bond };
    const h2 = { x: x + Math.cos(2.482) * bond, y: y + Math.sin(2.482) * bond };
    ctx.strokeStyle = `rgba(169,186,225,${0.5 * alpha})`;
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    ctx.moveTo(h1.x, h1.y);
    ctx.lineTo(x, y);
    ctx.lineTo(h2.x, h2.y);
    ctx.stroke();
    glow(x, y, oxygen * 4, "rgba(169,186,225,0.45)", alpha * 0.45);
    ctx.beginPath();
    ctx.arc(x, y, oxygen, 0, TAU);
    ctx.fillStyle = `rgba(236,231,217,${0.92 * alpha})`;
    ctx.fill();
    for (const atom of [h1, h2]) {
      ctx.beginPath();
      ctx.arc(atom.x, atom.y, oxygen * 0.6, 0, TAU);
      ctx.fillStyle = `rgba(169,186,225,${0.9 * alpha})`;
      ctx.fill();
    }
  }

  /** Molecules drift and bond before the drop, and return as the loop closes. */
  function drawMolecules(t: number): void {
    const fadeOut = 1 - smoothstep(0.26, 0.35, t);
    const fadeIn = smoothstep(0.88, 0.99, t);
    const alpha = Math.max(fadeOut, fadeIn);
    if (alpha <= 0.004) return;
    const anchor = dropAnchor(t);
    const converge = smoothstep(0.2, 0.34, t) * (1 - smoothstep(0.36, 0.44, t));
    const cluster = [
      { x: -0.17, y: -0.06, scale: 1 },
      { x: 0.16, y: -0.12, scale: 0.86 },
      { x: -0.02, y: -0.24, scale: 0.72 },
    ];
    // The bond closes over the first act: atoms approach, then hold.
    const reach = 1 + 0.9 * (1 - smoothstep(0.02, 0.18, t));
    for (let i = 0; i < cluster.length; i += 1) {
      const spec = cluster[i];
      const baseX = anchor.x + spec.x * width * 0.34;
      const baseY = anchor.y + spec.y * height * 0.6;
      const driftX = Math.sin(t * TAU * 2 + i * 2.1) * 6 * unit;
      const driftY = Math.cos(t * TAU * 2 + i * 1.7) * 4 * unit;
      drawMolecule(
        baseX + driftX + (anchor.x - baseX - driftX) * converge,
        baseY + driftY + (anchor.y - baseY - driftY) * converge,
        spec.scale * (1 - 0.45 * converge),
        alpha,
        reach,
      );
    }
  }

  function drawBackdrop(): void {
    if (!sky) return;
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, width, horizon);
    glow(centerX, height * 0.3, width * 0.42, "rgba(61,90,153,0.35)", 0.32);
    // Vapour overhead: the pink and cyan of the icon, breathed in.
    const drift = clock * 0.0004;
    glow(centerX + Math.sin(drift) * width * 0.18, height * 0.16, width * 0.3, "rgba(107,132,189,0.3)", 0.18);
    glow(centerX - Math.cos(drift * 1.2) * width * 0.22, height * 0.28, width * 0.22, "rgba(244,148,190,0.22)", 0.1);
    for (const mote of motes) {
      const raw = (mote.y - clock * 0.001 * mote.speed) % horizon;
      const y = raw < 0 ? raw + horizon : raw;
      const x = mote.x + Math.sin(clock * 0.0006 + mote.phase) * 6;
      ctx.fillStyle = `rgba(169,186,225,${mote.alpha})`;
      ctx.fillRect(x, y, mote.r, mote.r);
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
  function drawCaustics(): void {
    const t = clock * 0.00012;
    glow(centerX + Math.sin(t * 1.3) * width * 0.25, horizon + height * 0.12, width * 0.3, "rgba(107,132,189,0.35)", 0.3);
    glow(centerX - Math.cos(t * 0.9) * width * 0.3, horizon + height * 0.2, width * 0.22, "rgba(244,148,190,0.28)", 0.18);
    glow(centerX + Math.cos(t * 0.7) * width * 0.15, horizon + height * 0.06, width * 0.18, "rgba(159,216,232,0.3)", 0.15);
    // Focused light on the water: three thin, drifting lines of shimmer.
    ctx.save();
    ctx.globalCompositeOperation = "lighter";
    for (let i = 0; i < 3; i += 1) {
      const y = horizon + (height - horizon) * (0.22 + i * 0.24);
      const phase = clock * 0.0007 + i * 1.7;
      ctx.beginPath();
      for (let x = 0; x <= width; x += 16) {
        const wave = y + Math.sin(x * 0.012 + phase) * (2 + i) + Math.sin(x * 0.003 - phase * 0.6) * 3;
        if (x === 0) ctx.moveTo(x, wave);
        else ctx.lineTo(x, wave);
      }
      ctx.strokeStyle = i === 1 ? "rgba(244,148,190,0.07)" : "rgba(169,186,225,0.06)";
      ctx.lineWidth = 1;
      ctx.stroke();
    }
    ctx.restore();
  }

  function drawRipples(): void {
    for (const ripple of ripples) {
      if (ripple.age < 0) continue;
      const k = Math.min(1, ripple.age / 1.9);
      const radius = easeOutCubic(k) * ripple.target;
      const alpha = (1 - k) * 0.4;
      if (alpha <= 0.005) continue;
      ctx.beginPath();
      ctx.ellipse(centerX, centerY, radius, radius * FORESHORTEN, 0, 0, TAU);
      ctx.strokeStyle = `rgba(169,186,225,${alpha})`;
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.beginPath();
      ctx.ellipse(centerX, centerY, radius * 0.97, radius * 0.97 * FORESHORTEN, 0, 0, TAU);
      ctx.strokeStyle = `rgba(236,241,251,${alpha * 0.5})`;
      ctx.stroke();
    }
  }

  /** Each registry fades in on its own beat and is gone before the loop ends. */
  function netAt(ring: number, t: number): number {
    const start = 0.54 + ring * 0.05;
    return smoothstep(start, start + 0.14, t) * (1 - smoothstep(0.94, 1, t));
  }

  function drawNetwork(t: number): void {
    const turn = clock * 0.00002;
    for (let ring = 0; ring < RINGS.length; ring += 1) {
      const alpha = netAt(ring, t);
      if (alpha <= 0.004) continue;
      const spec = RINGS[ring];
      const rx = maxR * spec.radius;
      ctx.beginPath();
      ctx.ellipse(centerX, centerY, rx, rx * FORESHORTEN, 0, 0, TAU);
      ctx.strokeStyle = `rgba(169,186,225,${0.14 * alpha})`;
      ctx.lineWidth = 1;
      ctx.stroke();
      for (let node = 0; node < spec.nodes; node += 1) {
        const at = nodeAt(ring, node, turn);
        const pulse = 0.55 + 0.45 * Math.sin(clock * 0.0022 + node * 1.7 + ring);
        ctx.fillStyle =
          ring === 0
            ? `rgba(236,231,217,${alpha * pulse * 0.9})`
            : `rgba(169,186,225,${alpha * pulse * 0.8})`;
        const size = ring === 0 ? 2.2 : 1.8;
        ctx.fillRect(at.x - size / 2, at.y - size / 2, size, size);
      }
      // The registry names itself at the ring's left edge, but only when the
      // stage is wide enough that the three labels cannot collide.
      if (unit > 0.68) {
        ctx.font = `${Math.round(8 * unit)}px ${MONO}`;
        ctx.textAlign = "right";
        ctx.fillStyle = `rgba(141,138,162,${0.8 * alpha})`;
        ctx.fillText(spec.label, centerX - rx - 8, centerY + 3);
      }
    }

    for (let index = 0; index < BONDS.length; index += 1) {
      const [ring, inner, outer] = BONDS[index];
      const alpha = Math.min(netAt(ring, t), netAt(ring + 1, t));
      if (alpha <= 0.01) continue;
      const a = nodeAt(ring, inner, turn);
      const b = nodeAt(ring + 1, outer, turn);
      ctx.strokeStyle = `rgba(169,186,225,${0.16 * alpha})`;
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
      if (index % 4 === 0) {
        const frac = (clock * 0.00012 + hash01(index)) % 1;
        const x = a.x + (b.x - a.x) * frac;
        const y = a.y + (b.y - a.y) * frac;
        ctx.fillStyle = `rgba(236,241,251,${0.7 * alpha})`;
        ctx.fillRect(x - 0.9, y - 0.9, 1.8, 1.8);
      }
    }
  }

  function drawFallingDrop(t: number): void {
    const anchor = dropAnchor(t);
    if (anchor.opacity <= 0.004) return;

    // A shaft of light between the drop and the water it is about to meet.
    if (anchor.y < horizon) {
      const shaft = ctx.createLinearGradient(0, anchor.y, 0, horizon);
      shaft.addColorStop(0, "rgba(169,186,225,0.10)");
      shaft.addColorStop(1, "rgba(169,186,225,0)");
      const half = anchor.size * 0.22;
      ctx.fillStyle = shaft;
      ctx.beginPath();
      ctx.moveTo(anchor.x - half * 0.5, anchor.y);
      ctx.lineTo(anchor.x + half * 0.5, anchor.y);
      ctx.lineTo(anchor.x + half * 1.8, horizon);
      ctx.lineTo(anchor.x - half * 1.8, horizon);
      ctx.closePath();
      ctx.fill();
    }

    // Satellites spiral in while the drop gathers, then are part of it.
    const gather = 1 - smoothstep(0.24, 0.36, t);
    if (gather > 0.01) {
      for (let i = 0; i < 4; i += 1) {
        const angle = t * TAU * 3 + (i / 4) * TAU;
        const orbit = anchor.size * (0.42 + 0.18 * Math.sin(i * 2.3)) * (0.4 + gather);
        const x = anchor.x + Math.cos(angle) * orbit;
        const y = anchor.y + Math.sin(angle) * orbit * 0.7;
        ctx.beginPath();
        ctx.arc(x, y, 1.1 + (i % 2) * 0.8, 0, TAU);
        ctx.fillStyle = `rgba(169,186,225,${0.5 * gather * anchor.opacity})`;
        ctx.fill();
      }
    }

    // A faint mirror on the water while it falls.
    if (anchor.y < horizon - 2) {
      const mirror = horizon + (horizon - anchor.y) * 0.45;
      drawMark(anchor.x, mirror, anchor.size * 0.9, -anchor.stretch, anchor.opacity * 0.1);
    }
    drawDrop(anchor.x, anchor.y, anchor.size, anchor.stretch, anchor.opacity);
  }

  function drawSplash(): void {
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
      ctx.fillStyle =
        particle.tone > 0.78
          ? `rgba(244,148,190,${0.7 * life})`
          : `rgba(236,241,251,${0.8 * life})`;
      ctx.fill();
      ctx.restore();
    }

    if (impactAge < 0 || impactAge > 0.9) return;
    const k = impactAge / 0.9;
    const rise =
      Math.sin(Math.min(1, k * 1.5) * (Math.PI / 2)) * (1 - Math.max(0, (k - 0.35) / 0.65));
    const rim = (6 + k * 40) * unit;
    const flat = rim * FORESHORTEN;
    ctx.strokeStyle = `rgba(236,241,251,${0.28 * (1 - k)})`;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.ellipse(centerX, horizon, rim, flat, 0, Math.PI, TAU);
    ctx.stroke();
    for (let i = 0; i <= 10; i += 1) {
      const angle = Math.PI + (i / 10) * Math.PI;
      const bx = centerX + Math.cos(angle) * rim;
      const by = horizon + Math.sin(angle) * flat;
      const tip = rise * (14 + 16 * Math.sin((i / 10) * Math.PI)) * unit;
      ctx.beginPath();
      ctx.moveTo(bx, by);
      ctx.quadraticCurveTo(
        bx + Math.cos(angle) * 6 * unit,
        by - tip * 0.55,
        bx + Math.cos(angle) * 9 * unit,
        by - tip,
      );
      ctx.strokeStyle = `rgba(236,241,251,${0.32 * (1 - k)})`;
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(bx + Math.cos(angle) * 9 * unit, by - tip, 0.9, 0, TAU);
      ctx.fillStyle = `rgba(236,241,251,${0.55 * (1 - k)})`;
      ctx.fill();
    }
    ctx.beginPath();
    ctx.moveTo(centerX - 2, horizon);
    ctx.quadraticCurveTo(centerX - 4, horizon - rise * 26 * unit, centerX, horizon - rise * 40 * unit);
    ctx.strokeStyle = `rgba(236,241,251,${0.22 * (1 - k)})`;
    ctx.stroke();

    // The foam ring where the drop entered the water.
    if (impactAge < 0.5) {
      const foam = impactAge / 0.5;
      ctx.beginPath();
      ctx.ellipse(centerX, horizon, (8 + foam * 30) * unit, (8 + foam * 30) * unit * FORESHORTEN, 0, 0, TAU);
      ctx.strokeStyle = `rgba(236,241,251,${0.5 * (1 - foam)})`;
      ctx.stroke();
    }
  }

  function drawMist(): void {
    for (const mist of mists) {
      const life = mist.age / mist.life;
      if (life >= 1) continue;
      const alpha = Math.sin(life * Math.PI) * 0.35;
      ctx.fillStyle = `rgba(169,186,225,${alpha})`;
      ctx.fillRect(mist.x, mist.y, mist.r, mist.r);
    }
  }

  function drawFlash(): void {
    if (impactAge < 0 || impactAge > 0.4) return;
    glow(centerX, horizon, 90 * unit, "rgba(236,231,217,0.8)", (1 - impactAge / 0.4) * 0.7);
  }

  function draw(): void {
    const t = (clock % LOOP_MS) / LOOP_MS;
    ctx.clearRect(0, 0, width, height);
    drawBackdrop();
    drawMolecules(t);
    drawPool();
    drawCaustics();
    drawRipples();
    drawNetwork(t);
    drawFallingDrop(t);
    drawSplash();
    drawMist();
    drawFlash();
    if (vignette) {
      ctx.fillStyle = vignette;
      ctx.fillRect(0, 0, width, height);
    }
  }

  function burst(seed: number): void {
    impactAge = 0;
    const random = mulberry(seed * 7919 + 17);
    const power = Math.min(width, height * 1.5) * 0.5;
    splash = [];
    for (let i = 0; i < 44; i += 1) {
      const angle = -Math.PI * (0.1 + random() * 0.8);
      const speed = power * (0.25 + random() * 0.85);
      splash.push({
        x: centerX + (random() - 0.5) * 12,
        y: horizon,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed,
        r: 0.8 + random() * 2.1,
        age: 0,
        life: 0.6 + random() * 0.8,
        tone: random(),
      });
    }
    ripples = RINGS.map((ring, index) => ({
      age: -index * 0.18,
      target: maxR * ring.radius * 1.08,
      tone: index,
    }));
  }

  /** A block arrives: a fresh ring and a handful of droplets, no reset. */
  function pulse(): void {
    if (!running) return;
    ripples.push({ age: 0, target: maxR * 0.7, tone: 1 });
    for (let i = 0; i < 6; i += 1) {
      splash.push({
        x: centerX + (Math.random() - 0.5) * 16,
        y: horizon,
        vx: (Math.random() - 0.5) * 90 * unit,
        vy: -(60 + Math.random() * 90) * unit,
        r: 0.8 + Math.random() * 1.2,
        age: 0,
        life: 0.6 + Math.random() * 0.4,
        tone: Math.random(),
      });
    }
  }

  function spawnMist(): Mist {
    return {
      x: centerX + (Math.random() - 0.5) * maxR * 1.6,
      y: horizon + 2 + Math.random() * 12,
      vy: 18 + Math.random() * 26,
      drift: Math.random() * 6,
      age: 0,
      life: 2.6 + Math.random() * 2.2,
      r: 0.5 + Math.random() * 1.1,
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
      ripples = [];
      // Mists outlive the cycle on purpose: they are the next act's molecules.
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
    for (const ripple of ripples) ripple.age += dt;
    ripples = ripples.filter((ripple) => ripple.age < 2.2);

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
  const onResize = (): void => measure();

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
  const descent = svgNode("line", {
    x1: 180,
    y1: 76,
    x2: 180,
    y2: 146,
    stroke: "rgba(169,186,225,0.22)",
    "stroke-dasharray": "2 5",
  });
  svg.append(descent);
  PHASES.forEach((phase, index) => {
    const y = 22 + index * 24;
    svg.append(svgText(334, y, phase.name, "end", 7.5, "rgba(141,138,162,0.9)"));
  });

  // The mark, mid-fall: the official paths in a 768-unit artboard, scaled down.
  const mark = svgNode("g", { transform: "translate(162.7 36.7) scale(0.045)" });
  mark.append(
    svgNode("path", { d: MARK_DROPLET, fill: MARK_LIGHT }),
    svgNode("path", { d: MARK_BLADE, fill: MARK_INK }),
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

  // The splash: crown arc and three rings settling into the registries.
  svg.append(
    svgNode("ellipse", {
      cx: 180,
      cy: 150,
      rx: 22,
      ry: 6,
      fill: "none",
      stroke: "rgba(236,241,251,0.28)",
      "stroke-dasharray": "1 3",
    }),
  );
  RINGS.forEach((ring, index) => {
    const rx = 52 + index * 36;
    const ry = rx * FORESHORTEN;
    svg.append(
      svgNode("ellipse", {
        cx: 180,
        cy: 191,
        rx,
        ry,
        fill: "none",
        stroke: `rgba(169,186,225,${0.34 - index * 0.06})`,
      }),
    );
    for (let node = 0; node < ring.nodes; node += 1) {
      const angle = (node / ring.nodes) * TAU;
      svg.append(
        svgNode("circle", {
          cx: 180 + Math.cos(angle) * rx,
          cy: 191 + Math.sin(angle) * ry,
          r: index === 0 ? 1.3 : 1,
          fill: index === 0 ? "rgba(236,231,217,0.8)" : "rgba(169,186,225,0.6)",
        }),
      );
    }
  });

  // One legend row above the waterline, clear of the rings it names.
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
    const x = 72 + i * 26;
    const y = 138 - i * 8;
    svg.append(
      svgNode("circle", { cx: x, cy: y, r: 0.9, fill: `rgba(169,186,225,${0.12 + i * 0.02})` }),
    );
  }

  return svg;
}
