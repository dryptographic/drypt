/**
 * The drypt droplet: a calm caustic mark that opens into the network it
 * stands for - three rings of notes, nullifiers, and assets/issuers, pulsed
 * by new blocks.
 *
 * The expanded view is a canvas (device pixel ratio capped at 2, paused while
 * the window is hidden). With `prefers-reduced-motion` it is a static labelled
 * SVG instead. Both carry a text summary beside them.
 */

import { dropletMark } from "./mark.ts";
import { el } from "./ui.ts";

const SVG_NS = "http://www.w3.org/2000/svg";

type Ring = { label: string; radius: number; nodes: number; color: string };

/** Fraction of the available radius, so the rings scale with the stage. */
const RINGS: Ring[] = [
  { label: "notes", radius: 0.34, nodes: 10, color: "rgba(95, 227, 207, 0.9)" },
  { label: "nullifiers", radius: 0.62, nodes: 16, color: "rgba(127, 212, 255, 0.85)" },
  { label: "assets · issuers", radius: 0.9, nodes: 22, color: "rgba(143, 179, 177, 0.8)" },
];

const AMBIENT_MS = 3_500;

let instances = 0;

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
  instances += 1;
  const stageId = `droplet-stage-${instances}`;
  const reduced =
    typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  const canvas = document.createElement("canvas");
  canvas.className = "droplet-canvas";
  canvas.setAttribute("role", "img");
  canvas.setAttribute(
    "aria-label",
    "drypt network: concentric rings of notes, nullifiers, and assets and issuers",
  );
  const still = el("div", { class: "droplet-still" });
  if (reduced) still.append(staticNetwork());
  else still.hidden = true;

  const stage = el(
    "div",
    { class: "droplet-stage", id: stageId, hidden: "" },
    canvas,
    still,
    el(
      "p",
      { class: "droplet-summary" },
      "From the middle out: notes the chain has seen, nullifiers it has spent, and the asset and issuer registry around both. A pulse marks a new block.",
    ),
  );

  const toggler = el(
    "button",
    {
      class: "droplet-mark",
      type: "button",
      "aria-expanded": "false",
      "aria-controls": stageId,
    },
    el("span", { class: "droplet-caustic", "aria-hidden": "true" }, dropletMark(96)),
    el("span", { class: "droplet-hint" }, "Open the network"),
  );

  const wrap = el("div", { class: "droplet" }, toggler, stage);
  host.append(wrap);

  const context = canvas.getContext("2d");
  let expanded = false;
  let running = false;
  let frame = 0;
  let last = 0;
  let width = 0;
  let height = 0;
  let pulses: Array<{ ring: number; t: number }> = [];
  let nextRing = 0;
  let ambient = 0;

  function resize(): void {
    if (!context) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    width = stage.clientWidth;
    height = Math.max(220, Math.min(360, Math.round(width * 0.56)));
    canvas.width = Math.max(1, Math.round(width * ratio));
    canvas.height = Math.max(1, Math.round(height * ratio));
    canvas.style.height = `${height}px`;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
  }

  function pulse(): void {
    pulses.push({ ring: nextRing % RINGS.length, t: 0 });
    nextRing += 1;
  }

  function draw(): void {
    if (!context) return;
    context.clearRect(0, 0, width, height);
    const cx = width / 2;
    const cy = height / 2;
    const max = Math.min(width, height) / 2 - 12;

    for (const ring of RINGS) {
      const radius = max * ring.radius;
      context.beginPath();
      context.arc(cx, cy, radius, 0, Math.PI * 2);
      context.strokeStyle = "rgba(159, 216, 210, 0.14)";
      context.lineWidth = 1;
      context.stroke();

      for (let index = 0; index < ring.nodes; index += 1) {
        const angle = (index / ring.nodes) * Math.PI * 2 - last * 0.00004 * (1 + ring.radius);
        const x = cx + Math.cos(angle) * radius;
        const y = cy + Math.sin(angle) * radius;
        context.fillStyle = ring.color;
        context.fillRect(x - 1.5, y - 1.5, 3, 3);
      }

      context.fillStyle = "rgba(143, 179, 177, 0.85)";
      context.font = "10px ui-monospace, SFMono-Regular, Menlo, monospace";
      context.textAlign = "center";
      context.fillText(ring.label, cx, cy - radius - 6);
    }

    for (const pulse of pulses) {
      const ring = RINGS[pulse.ring];
      const radius = max * ring.radius;
      const angle = pulse.t * Math.PI * 2;
      context.beginPath();
      context.arc(cx + Math.cos(angle) * radius, cy + Math.sin(angle) * radius, 2.4, 0, Math.PI * 2);
      context.fillStyle = "rgba(165, 243, 229, 0.95)";
      context.fill();
    }
  }

  function tick(now: number): void {
    if (!running) return;
    const delta = Math.min(now - last, 64) || 16;
    last = now;
    for (const pulse of pulses) pulse.t += delta / 1_800;
    pulses = pulses.filter((pulse) => pulse.t <= 1);
    ambient += delta;
    if (ambient >= AMBIENT_MS) {
      ambient = 0;
      pulse();
    }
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

  function setExpanded(next: boolean): void {
    expanded = next;
    toggler.setAttribute("aria-expanded", String(next));
    stage.hidden = !next;
    toggler.querySelector(".droplet-hint")!.textContent = next ? "Close the network" : "Open the network";
    if (!next) {
      stop();
      return;
    }
    if (reduced) {
      drawStill();
      return;
    }
    resize();
    start();
  }

  function drawStill(): void {
    still.replaceChildren(staticNetwork());
  }

  toggler.addEventListener("click", () => setExpanded(!expanded));
  const onBlock = (): void => pulse();
  const onVisibility = (): void => {
    if (document.hidden) stop();
    else if (expanded) start();
  };
  window.addEventListener("drypt:block", onBlock);
  document.addEventListener("visibilitychange", onVisibility);
  window.addEventListener("resize", resize);

  return () => {
    stop();
    window.removeEventListener("drypt:block", onBlock);
    document.removeEventListener("visibilitychange", onVisibility);
    window.removeEventListener("resize", resize);
  };
}

/** The reduced-motion view: the same three rings, labelled, standing still. */
function staticNetwork(): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 320 200");
  svg.setAttribute("class", "droplet-svg");
  svg.setAttribute("aria-hidden", "true");
  const cx = 160;
  const cy = 104;
  const max = 86;
  for (const ring of RINGS) {
    const circle = document.createElementNS(SVG_NS, "circle");
    circle.setAttribute("cx", String(cx));
    circle.setAttribute("cy", String(cy));
    circle.setAttribute("r", String(max * ring.radius));
    circle.setAttribute("fill", "none");
    circle.setAttribute("stroke", "rgba(159, 216, 210, 0.28)");
    svg.append(circle);
    const label = document.createElementNS(SVG_NS, "text");
    label.setAttribute("x", String(cx));
    label.setAttribute("y", String(cy - max * ring.radius - 5));
    label.setAttribute("text-anchor", "middle");
    label.setAttribute("fill", "rgba(143, 179, 177, 0.9)");
    label.setAttribute("font-family", "ui-monospace, SFMono-Regular, Menlo, monospace");
    label.setAttribute("font-size", "9");
    label.textContent = ring.label;
    svg.append(label);
  }
  return svg;
}
