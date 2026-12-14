/**
 * The dryp mark: one droplet on a waterline, the wave that replaces a candle.
 *
 * A candle answers "what were the open, high, low and close of a bucket?".
 * drypt cannot answer that honestly: the chain hides amounts, blocks carry no
 * consensus clock, and a pool price is a live observation rather than a
 * recorded trade. So a mark carries only what is known - where the series sat
 * when it was observed, how heavy the observation was, and when it happened -
 * and the waterline connects the marks instead of drawing a body and wicks.
 *
 * The math here is pure and runs outside a browser; only the renderer touches
 * the DOM, and it does so when called, never at import time.
 */

/** One mark: a value observed at a time (or at an unknown time). */
export type WavePoint = {
  /** Unix milliseconds, or null when the source carries no time. */
  at: number | null;
  /** The value the mark sits at. For a waterline this is already cumulative. */
  value: number;
  /** Relative ink: a busier block draws a larger droplet. */
  weight?: number;
  /** Short caption for the mark's tooltip. */
  label?: string;
  /** Exact value when `value` is a lossy number (a u128 total, say). */
  exact?: string;
};

export type WaveTone = "notes" | "nullifiers" | "mint" | "price" | "wallet";

export type WaveOptions = {
  label: string;
  /** Extra sentence folded into the accessible description. */
  summary?: string;
  tone?: WaveTone;
  /** Formats a value for the axis and the tooltip. */
  format?: (value: number) => string;
  /** Shown when there is nothing timed to draw. */
  empty?: string;
  /** A tighter layout for a card grid. */
  compact?: boolean;
};

const SVG_NS = "http://www.w3.org/2000/svg";
const WIDTH = 640;
const HEIGHT = 132;
const PAD = { left: 10, right: 10, top: 12, bottom: 16 };

/** Timed, finite points in time order. Untimed points are not drawn. */
export function timed(points: WavePoint[]): Array<WavePoint & { at: number }> {
  return points
    .filter(
      (point): point is WavePoint & { at: number } =>
        point.at !== null && Number.isFinite(point.at) && Number.isFinite(point.value),
    )
    .sort((a, b) => a.at - b.at);
}

/** Running sum, the waterline under a series of deltas. */
export function running(values: number[]): number[] {
  let total = 0;
  return values.map((value) => {
    total += value;
    return total;
  });
}

/** The smallest and largest value; both zero for an empty series. */
export function extent(values: number[]): { min: number; max: number } {
  if (values.length === 0) return { min: 0, max: 0 };
  let min = values[0];
  let max = values[0];
  for (const value of values) {
    if (value < min) min = value;
    if (value > max) max = value;
  }
  return { min, max };
}

/** Maps a value from one interval onto another, clamping a degenerate domain. */
export function project(value: number, domain: [number, number], range: [number, number]): number {
  const [d0, d1] = domain;
  const [r0, r1] = range;
  if (d1 === d0) return (r0 + r1) / 2;
  return r0 + ((value - d0) / (d1 - d0)) * (r1 - r0);
}

/** A teardrop with its point at the top and its belly at `radius`. */
export function dropletPath(radius: number): string {
  const h = radius;
  const w = radius * 0.72;
  return [
    `M0 ${-h}`,
    `C${w} ${-h * 0.25} ${w} ${h * 0.45} 0 ${h}`,
    `C${-w} ${h * 0.45} ${-w} ${-h * 0.25} 0 ${-h}`,
    "Z",
  ].join(" ");
}

/** A short, honest duration: "42s", "12m", "3h", "2d". */
export function spanLabel(from: number, to: number): string {
  const ms = Math.max(0, to - from);
  const seconds = Math.round(ms / 1_000);
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours}h`;
  return `${Math.round(hours / 24)}d`;
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

/** Wall clock in UTC: a chain tool has no business guessing a time zone. */
export function clockLabel(at: number): string {
  const date = new Date(at);
  return `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}`;
}

/** A compact number for an axis, when the caller has no formatter. */
export function compact(value: number): string {
  const magnitude = Math.abs(value);
  if (magnitude >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (magnitude >= 1_000) return `${(value / 1_000).toFixed(1)}k`;
  if (magnitude > 0 && magnitude < 1) return value.toFixed(2);
  return String(Math.round(value));
}

function svg<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string> = {},
): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [name, value] of Object.entries(attrs)) node.setAttribute(name, value);
  return node;
}

/**
 * Renders one wave. With fewer than two timed points it draws what it has and
 * says so - it never invents a time for a mark.
 */
export function waveElement(points: WavePoint[], options: WaveOptions): HTMLElement {
  const format = options.format ?? compact;
  const figure = document.createElement("figure");
  figure.className = `wave${options.compact ? " wave-compact" : ""}${
    options.tone ? ` wave-tone-${options.tone}` : ""
  }`;

  const caption = document.createElement("figcaption");
  caption.className = "wave-head";
  const label = document.createElement("span");
  label.className = "wave-label";
  label.textContent = options.label;
  caption.append(label);
  figure.append(caption);

  const marks = timed(points);
  if (marks.length === 0) {
    figure.append(emptyState(options.empty ?? "No timed marks yet."));
    return figure;
  }

  const values = marks.map((mark) => mark.value);
  const bounds = extent(values);
  const spread = bounds.max - bounds.min;
  const room = spread === 0 ? Math.max(1, Math.abs(bounds.max) * 0.1) : spread * 0.12;
  const yDomain: [number, number] = [bounds.min - room, bounds.max + room];
  const first = marks[0].at;
  const last = marks[marks.length - 1].at;
  const xDomain: [number, number] = last === first ? [first - 1, last + 1] : [first, last];
  const xRange: [number, number] = [PAD.left, WIDTH - PAD.right];
  const yRange: [number, number] = [HEIGHT - PAD.bottom, PAD.top];

  const chart = svg("svg", {
    viewBox: `0 0 ${WIDTH} ${HEIGHT}`,
    class: "wave-svg",
    role: "img",
    "aria-label": `${options.label}: ${marks.length} mark${marks.length === 1 ? "" : "s"}${
      marks.length > 1 ? ` over ${spanLabel(first, last)}` : ""
    }, from ${format(bounds.min)} to ${format(bounds.max)}.${options.summary ? ` ${options.summary}` : ""}`,
  });

  // Three faint rules: enough to read a scale, no decoration. Values live
  // as HTML below the chart so they stay legible at any width.
  for (let step = 0; step <= 2; step += 1) {
    const value = yDomain[0] + ((yDomain[1] - yDomain[0]) * step) / 2;
    const y = project(value, yDomain, yRange);
    chart.append(
      svg("line", {
        x1: String(PAD.left),
        x2: String(WIDTH - PAD.right),
        y1: String(y),
        y2: String(y),
        class: "wave-grid",
      }),
    );
  }

  // A waterline that crosses zero earns a zero rule: the sign is the story.
  if (yDomain[0] < 0 && yDomain[1] > 0) {
    const zero = project(0, yDomain, yRange);
    chart.append(
      svg("line", {
        x1: String(PAD.left),
        x2: String(WIDTH - PAD.right),
        y1: String(zero),
        y2: String(zero),
        class: "wave-zero",
      }),
    );
  }

  const line = marks
    .map((mark, index) => {
      const x = project(mark.at, xDomain, xRange);
      const y = project(mark.value, yDomain, yRange);
      return `${index === 0 ? "M" : "L"}${x.toFixed(2)} ${y.toFixed(2)}`;
    })
    .join(" ");
  chart.append(svg("path", { d: line, class: "wave-line", fill: "none" }));

  const heaviest = Math.max(1, ...marks.map((mark) => mark.weight ?? 1));
  for (const mark of marks) {
    const x = project(mark.at, xDomain, xRange);
    const y = project(mark.value, yDomain, yRange);
    const weight = Math.max(0, mark.weight ?? 1);
    const radius = marks.length === 1 ? 4 : 2.8 + 2.6 * Math.sqrt(weight / heaviest);
    const group = svg("g", { transform: `translate(${x.toFixed(2)} ${y.toFixed(2)})` });
    const title = svg("title");
    title.textContent = [
      mark.label,
      mark.exact ?? format(mark.value),
      clockLabel(mark.at),
    ]
      .filter((part): part is string => Boolean(part))
      .join(" · ");
    group.append(title, svg("path", { d: dropletPath(radius), class: "wave-mark" }));
    chart.append(group);
  }

  figure.append(chart);

  const axis = document.createElement("div");
  axis.className = "wave-axis-row";
  const from = document.createElement("span");
  from.textContent = clockLabel(first);
  const range = document.createElement("span");
  range.textContent = `${format(bounds.min)} – ${format(bounds.max)}`;
  const to = document.createElement("span");
  to.textContent =
    marks.length > 1 ? `${clockLabel(last)} · ${spanLabel(first, last)} UTC` : "one mark";
  axis.append(from, range, to);
  figure.append(axis);
  return figure;
}

function emptyState(text: string): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "wave-empty";
  const mark = svg("svg", { viewBox: "-8 -10 16 20", class: "wave-empty-mark", "aria-hidden": "true" });
  mark.append(svg("path", { d: dropletPath(5), class: "wave-mark" }));
  const line = document.createElement("p");
  line.textContent = text;
  wrap.append(mark, line);
  return wrap;
}
