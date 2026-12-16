/**
 * The drypt network as the life cycle of water.
 *
 * One drop falls through five strata: vapour (issuance), precipitation (a
 * mint), seep (the market), the aquifer (the ledger) and the spring (your
 * wallet). At each crossing it leaves an H2O triplet that condenses onto the
 * registry rings, and mist rises from the spring back to the vapour so the
 * cycle closes. The view is always open: it is the hero, not a dialog.
 *
 * The canvas caps device pixel ratio at 2, pauses while the window is hidden,
 * and yields to a static labelled SVG under `prefers-reduced-motion`.
 */

import { dropletMark } from "./mark.ts";
import { el } from "./ui.ts";

const SVG_NS = "http://www.w3.org/2000/svg";

type Ring = { label: string; radius: number; nodes: number; color: string };

/** Fraction of the available radius, so the rings scale with the stage. */
const RINGS: Ring[] = [
  { label: "notes", radius: 0.34, nodes: 10, color: "rgba(236, 231, 217, 0.9)" },
  { label: "nullifiers", radius: 0.62, nodes: 16, color: "rgba(169, 186, 225, 0.85)" },
  { label: "assets · issuers", radius: 0.9, nodes: 22, color: "rgba(141, 138, 162, 0.8)" },
];

/** The descent, top to bottom; each stratum feeds one registry ring. */
type Phase = { name: string; at: number; ring: number };

const PHASES: Phase[] = [
  { name: "vapour", at: 0.1, ring: 2 },
  { name: "precipitation", at: 0.28, ring: 2 },
  { name: "seep", at: 0.46, ring: 1 },
  { name: "aquifer", at: 0.64, ring: 0 },
  { name: "spring", at: 0.84, ring: 0 },
];

const OXYGEN = "rgba(236, 231, 217, 0.95)";
const HYDROGEN = "rgba(169, 186, 225, 0.9)";
const STRATA = "rgba(169, 186, 225, 0.14)";
const LABEL = "rgba(141, 138, 162, 0.85)";
const MONO = "10px ui-monospace, SFMono-Regular, Menlo, monospace";

const AMBIENT_MS = 3_800;
const TRIPLET_MS = 1_500;
const MIST_MS = 2_400;
/** Fraction of the stage height a drop falls per millisecond. */
const DROP_SPEED = 0.00016;
/** Concurrent drops and triplets: the whole scene stays well under 80 atoms. */
const MAX_DROPS = 3;
const MAX_TRIPLETS = 12;

type Drop = { x: number; y: number; crossed: number };
type Triplet = { phase: number; ring: number; node: number; t: number };
type Mist = { x: number; startY: number; t: number; drift: number };

export type DropletOptions = {
  /** False renders only the calm caustic mark (the onboarding hero). */
  expandable?: boolean;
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
    "The drypt network as the life cycle of water: one drop falls through vapour, precipitation, seep, the aquifer and the spring, condensing onto three registry rings for notes, nullifiers, and assets and issuers, while mist rises back to the top",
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
    el(
      "p",
      { class: "droplet-summary" },
      "The money as water: vapour is issuance, precipitation is a mint, seep is the market, the aquifer is the ledger, the spring is your wallet. Each crossing leaves a water molecule on the registries, and the mist carries the cycle back to the top. A pulse marks a new block.",
    ),
  );
  host.append(el("div", { class: "droplet" }, stage));

  const context = canvas.getContext("2d");
  let running = false;
  let frame = 0;
  let last = 0;
  let width = 0;
  let height = 0;
  let clock = 0;
  let ambient = 0;
  let drops: Drop[] = [];
  let triplets: Triplet[] = [];
  let mists: Mist[] = [];

  const centerX = (): number => width / 2;
  const centerY = (): number => height / 2;
  const maxRadius = (): number => Math.min(width * 0.4, height * 0.42);

  function resize(): void {
    if (!context) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    width = stage.clientWidth;
    height = Math.max(260, Math.min(420, Math.round(width * 0.62)));
    canvas.width = Math.max(1, Math.round(width * ratio));
    canvas.height = Math.max(1, Math.round(height * ratio));
    canvas.style.height = `${height}px`;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    draw();
  }

  /** A ring node's current place; rings turn slowly so the scene breathes. */
  function nodeAt(ring: number, node: number): { x: number; y: number } {
    const spec = RINGS[ring];
    const radius = maxRadius() * spec.radius;
    const angle = (node / spec.nodes) * Math.PI * 2 - clock * 0.00004 * (1 + spec.radius);
    return { x: centerX() + Math.cos(angle) * radius, y: centerY() + Math.sin(angle) * radius };
  }

  function spawnDrop(): void {
    if (drops.length >= MAX_DROPS) return;
    drops.push({ x: centerX() + (Math.random() - 0.5) * 12, y: -6, crossed: 0 });
  }

  function drawDrop(drop: Drop): void {
    if (!context) return;
    context.beginPath();
    context.moveTo(drop.x, drop.y - 7);
    context.bezierCurveTo(drop.x + 4, drop.y - 2, drop.x + 3, drop.y + 3, drop.x, drop.y + 3);
    context.bezierCurveTo(drop.x - 3, drop.y + 3, drop.x - 4, drop.y - 2, drop.x, drop.y - 7);
    context.fillStyle = HYDROGEN;
    context.fill();
  }

  /** One water molecule: oxygen at the centre, two hydrogens at 104.5 degrees. */
  function drawTriplet(triplet: Triplet): void {
    if (!context) return;
    const target = nodeAt(triplet.ring, triplet.node);
    const startX = centerX();
    const startY = height * PHASES[triplet.phase].at;
    const progress = Math.min(1, triplet.t);
    const ease = 1 - Math.pow(1 - progress, 3);
    const x = startX + (target.x - startX) * ease;
    const y = startY + (target.y - startY) * ease;
    const alpha = progress < 0.15 ? progress / 0.15 : 1 - Math.max(0, (progress - 0.7) / 0.3);
    const bond = 4.4;
    const h1 = { x: x + Math.cos(-2.4827) * bond, y: y + Math.sin(-2.4827) * bond };
    const h2 = { x: x + Math.cos(-0.6589) * bond, y: y + Math.sin(-0.6589) * bond };

    context.globalAlpha = Math.max(0, alpha);
    context.strokeStyle = "rgba(169, 186, 225, 0.55)";
    context.lineWidth = 0.7;
    context.beginPath();
    context.moveTo(h1.x, h1.y);
    context.lineTo(x, y);
    context.lineTo(h2.x, h2.y);
    context.stroke();
    for (const atom of [h1, h2]) {
      context.beginPath();
      context.arc(atom.x, atom.y, 1.5, 0, Math.PI * 2);
      context.fillStyle = HYDROGEN;
      context.fill();
    }
    context.beginPath();
    context.arc(x, y, 2.6, 0, Math.PI * 2);
    context.fillStyle = OXYGEN;
    context.fill();
    context.globalAlpha = 1;
  }

  function drawMist(mist: Mist): void {
    if (!context) return;
    const vapourY = height * PHASES[0].at;
    const y = mist.startY + (vapourY - mist.startY) * mist.t;
    context.fillStyle = `rgba(169, 186, 225, ${(1 - mist.t) * 0.45})`;
    context.fillRect(mist.x + mist.drift * mist.t, y, 1.2, 1.2);
  }

  function draw(): void {
    if (!context) return;
    context.clearRect(0, 0, width, height);

    // The column the drop travels down.
    context.strokeStyle = "rgba(169, 186, 225, 0.1)";
    context.setLineDash([2, 6]);
    context.beginPath();
    context.moveTo(centerX(), 0);
    context.lineTo(centerX(), height);
    context.stroke();
    context.setLineDash([]);

    // The five strata, labelled in their own names.
    const rx = Math.min(width * 0.42, 320);
    context.font = MONO;
    context.textAlign = "left";
    for (const phase of PHASES) {
      const y = height * phase.at;
      context.beginPath();
      context.ellipse(centerX(), y, rx, 9, 0, 0, Math.PI * 2);
      context.strokeStyle = STRATA;
      context.lineWidth = 1;
      context.stroke();
      context.fillStyle = LABEL;
      context.fillText(phase.name, centerX() - rx, y - 9);
    }

    // The registries the molecules condense onto.
    for (let ring = 0; ring < RINGS.length; ring += 1) {
      const spec = RINGS[ring];
      const radius = maxRadius() * spec.radius;
      context.beginPath();
      context.arc(centerX(), centerY(), radius, 0, Math.PI * 2);
      context.strokeStyle = "rgba(169, 186, 225, 0.14)";
      context.stroke();
      for (let node = 0; node < spec.nodes; node += 1) {
        const at = nodeAt(ring, node);
        context.fillStyle = spec.color;
        context.fillRect(at.x - 1.5, at.y - 1.5, 3, 3);
      }
      context.fillStyle = LABEL;
      context.font = MONO;
      context.textAlign = "center";
      context.fillText(spec.label, centerX(), centerY() - radius - 6);
    }

    for (const drop of drops) drawDrop(drop);
    for (const triplet of triplets) drawTriplet(triplet);
    for (const mist of mists) drawMist(mist);
  }

  function tick(now: number): void {
    if (!running) return;
    const delta = Math.min(now - last, 64) || 16;
    last = now;
    clock += delta;
    ambient += delta;
    if (ambient >= AMBIENT_MS) {
      ambient = 0;
      spawnDrop();
    }

    for (const drop of drops) {
      drop.y += height * DROP_SPEED * delta;
      const phase = PHASES[drop.crossed];
      if (phase && drop.y >= height * phase.at) {
        if (triplets.length < MAX_TRIPLETS) {
          triplets.push({
            phase: drop.crossed,
            ring: phase.ring,
            node: Math.floor(Math.random() * RINGS[phase.ring].nodes),
            t: 0,
          });
        }
        drop.crossed += 1;
      }
    }
    const spring = height * PHASES[PHASES.length - 1].at;
    drops = drops.filter((drop) => {
      if (drop.y < spring) return true;
      mists.push({ x: drop.x, startY: spring, t: 0, drift: (Math.random() - 0.5) * 24 });
      return false;
    });

    for (const triplet of triplets) triplet.t += delta / TRIPLET_MS;
    triplets = triplets.filter((triplet) => triplet.t < 1);
    for (const mist of mists) mist.t += delta / MIST_MS;
    mists = mists.filter((mist) => mist.t < 1);

    draw();
    frame = requestAnimationFrame(tick);
  }

  function start(): void {
    if (running || reduced || !context) return;
    running = true;
    last = performance.now();
    ambient = 0;
    frame = requestAnimationFrame(tick);
  }

  function stop(): void {
    running = false;
    cancelAnimationFrame(frame);
  }

  const onBlock = (): void => spawnDrop();
  const onVisibility = (): void => {
    if (document.hidden) stop();
    else start();
  };
  const onResize = (): void => {
    if (!reduced) resize();
  };

  window.addEventListener("drypt:block", onBlock);
  document.addEventListener("visibilitychange", onVisibility);
  window.addEventListener("resize", onResize);

  if (!reduced) {
    resize();
    spawnDrop();
    start();
  }

  return () => {
    stop();
    window.removeEventListener("drypt:block", onBlock);
    document.removeEventListener("visibilitychange", onVisibility);
    window.removeEventListener("resize", onResize);
  };
}

/** The reduced-motion view: the same descent and rings, labelled, standing still. */
function staticCycle(): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 320 220");
  svg.setAttribute("class", "droplet-svg");
  svg.setAttribute("aria-hidden", "true");

  const text = (x: number, y: number, content: string, anchor: string): void => {
    const label = document.createElementNS(SVG_NS, "text");
    label.setAttribute("x", String(x));
    label.setAttribute("y", String(y));
    label.setAttribute("text-anchor", anchor);
    label.setAttribute("fill", LABEL);
    label.setAttribute("font-family", "ui-monospace, SFMono-Regular, Menlo, monospace");
    label.setAttribute("font-size", "9");
    label.textContent = content;
    svg.append(label);
  };

  for (const phase of PHASES) {
    const y = 220 * phase.at;
    const ellipse = document.createElementNS(SVG_NS, "ellipse");
    ellipse.setAttribute("cx", "160");
    ellipse.setAttribute("cy", String(y));
    ellipse.setAttribute("rx", "128");
    ellipse.setAttribute("ry", "7");
    ellipse.setAttribute("fill", "none");
    ellipse.setAttribute("stroke", STRATA);
    svg.append(ellipse);
    text(32, y - 6, phase.name, "start");
  }

  for (const ring of RINGS) {
    const circle = document.createElementNS(SVG_NS, "circle");
    circle.setAttribute("cx", "160");
    circle.setAttribute("cy", "110");
    circle.setAttribute("r", String(86 * ring.radius));
    circle.setAttribute("fill", "none");
    circle.setAttribute("stroke", "rgba(169, 186, 225, 0.3)");
    svg.append(circle);
    text(160, 110 - 86 * ring.radius - 4, ring.label, "middle");
  }

  // One falling drop and one condensed molecule, so the still reads as the cycle.
  const drop = document.createElementNS(SVG_NS, "circle");
  drop.setAttribute("cx", "160");
  drop.setAttribute("cy", "64");
  drop.setAttribute("r", "2.2");
  drop.setAttribute("fill", HYDROGEN);
  svg.append(drop);
  const oxygen = document.createElementNS(SVG_NS, "circle");
  oxygen.setAttribute("cx", "186");
  oxygen.setAttribute("cy", "151");
  oxygen.setAttribute("r", "2.6");
  oxygen.setAttribute("fill", OXYGEN);
  svg.append(oxygen);
  for (const [dx, dy] of [
    [-4.1, -1.6],
    [1.6, -4.1],
  ]) {
    const hydrogen = document.createElementNS(SVG_NS, "circle");
    hydrogen.setAttribute("cx", String(186 + dx));
    hydrogen.setAttribute("cy", String(151 + dy));
    hydrogen.setAttribute("r", "1.5");
    hydrogen.setAttribute("fill", HYDROGEN);
    svg.append(hydrogen);
  }
  return svg;
}
