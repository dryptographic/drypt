/**
 * The motion language of the network view: named curves, one beat table,
 * and the small physics that shape the water.
 *
 * Every act draws from this vocabulary, so retiming the piece is editing one
 * number here rather than hunting through the drawing code. All of it is
 * deterministic: no wall clock, no randomness, no default CSS easings.
 */

const TAU = Math.PI * 2;

function clamp(value: number, low: number, high: number): number {
  return Math.min(high, Math.max(low, value));
}

/** 0 before a, 1 after b, smooth between. */
export function smoothstep(a: number, b: number, x: number): number {
  const t = clamp((x - a) / (b - a || 1), 0, 1);
  return t * t * (3 - 2 * t);
}

/** How far t has travelled from one loop fraction to another, in [0, 1]. */
export function span(t: number, from: number, to: number): number {
  return clamp((t - from) / (to - from || 1), 0, 1);
}

/**
 * A cubic-bezier easing, sampled the way CSS samples it: solve x(t) for the
 * parameter, then read y. Newton first, bisection when the slope vanishes.
 */
export function bezier(x1: number, y1: number, x2: number, y2: number): (x: number) => number {
  const cx = 3 * x1;
  const bx = 3 * (x2 - x1) - cx;
  const ax = 1 - cx - bx;
  const cy = 3 * y1;
  const by = 3 * (y2 - y1) - cy;
  const ay = 1 - cy - by;
  const sampleX = (t: number): number => ((ax * t + bx) * t + cx) * t;
  const sampleY = (t: number): number => ((ay * t + by) * t + cy) * t;
  const slopeX = (t: number): number => (3 * ax * t + 2 * bx) * t + cx;
  return (x: number): number => {
    const target = clamp(x, 0, 1);
    let t = target;
    for (let i = 0; i < 8; i += 1) {
      const dx = sampleX(t) - target;
      if (Math.abs(dx) < 1e-6) return sampleY(t);
      const slope = slopeX(t);
      if (Math.abs(slope) < 1e-6) break;
      t = clamp(t - dx / slope, 0, 1);
    }
    let low = 0;
    let high = 1;
    t = target;
    for (let i = 0; i < 24; i += 1) {
      const x = sampleX(t);
      if (Math.abs(x - target) < 1e-6) break;
      if (x < target) low = t;
      else high = t;
      t = (low + high) / 2;
    }
    return sampleY(t);
  };
}

/**
 * The analytic step response of a damped spring, in seconds.
 * zeta >= 1 settles without overshoot; below it rings once and dies.
 */
export function spring(t: number, stiffness = 120, damping = 21, mass = 1): number {
  const x = Math.max(0, t);
  const w0 = Math.sqrt(stiffness / mass);
  const zeta = damping / (2 * Math.sqrt(stiffness * mass));
  if (zeta >= 1) return 1 - Math.exp(-w0 * x) * (1 + w0 * x);
  const wd = w0 * Math.sqrt(1 - zeta * zeta);
  return 1 - Math.exp(-zeta * w0 * x) * (Math.cos(wd * x) + ((zeta * w0) / wd) * Math.sin(wd * x));
}

/**
 * A bond snapping shut: the slow lead-in of a taut thread, one overshoot to
 * 1.06, then a damped settle at 3.2 Hz. The only overshoot in the piece.
 */
export function snap(t: number): number {
  const x = clamp(t, 0, 1);
  if (x < 0.72) return bezier(0.5, 0, 0.6, 1)(x / 0.72) * 0.94;
  const s = (x - 0.72) / 0.28;
  // The last 28% of 220ms is the 22ms overshoot: up to 1.06, then a settle.
  if (s <= 0.35) return 0.94 + 0.12 * Math.sin((Math.PI / 2) * (s / 0.35));
  const settle = (s - 0.35) / 0.65;
  return 1 + 0.06 * Math.cos(settle * TAU * 1.1) * Math.exp(-4 * settle);
}

/**
 * A drop falling through air with drag, as a fraction of the distance:
 * v(t) = v-inf * tanh(g t / v-inf), integrated. Starts at rest, ends near
 * terminal speed: no easing curve is involved.
 */
export function fallProgress(t: number): number {
  const s = clamp(t, 0, 1);
  return Math.log(Math.cosh(2 * s)) / Math.log(Math.cosh(2));
}

/** The same fall's speed, 0..1: the stretch the drop carries is read off it. */
export function fallSpeed(t: number): number {
  const s = clamp(t, 0, 1);
  return Math.tanh(2 * s) / Math.tanh(2);
}

/** The held breath: a sine that fades, in [-1, 1]. Scale by BREATH_GAIN. */
export function breathe(seconds: number): number {
  return Math.sin(seconds * TAU * 0.8) * Math.exp(-0.6 * seconds);
}

/** How much the held drop swells at the top of a breath. */
export const BREATH_GAIN = 0.005;

/** A ring's radius: it spreads as the root of its age, then stops. */
export function crestRadius(age: number, target: number, reach = 1.9): number {
  return target * Math.sqrt(clamp(age / reach, 0, 1));
}

/**
 * A ring's height: energy spread over a growing circumference, then damping.
 * The near side of the pool is always a little taller than the far side.
 */
export function crestAmplitude(a0: number, r0: number, r: number, age: number, tau: number): number {
  if (r <= 0) return 0;
  return a0 * Math.sqrt(r0 / r) * Math.exp(-age / tau);
}

/** One point of a spiral: the crest at base, wound out by the pitch. */
export function spiralRadius(base: number, pitch: number, theta: number): number {
  return base + (pitch * theta) / TAU;
}

/** The pitch that makes crest k at a full turn meet crest k+1 at zero. */
export function joinPitch(spacing: number, progress: number): number {
  return spacing * clamp(progress, 0, 1);
}

/** The eight curves the whole piece is cut from. */
export const MOTION = {
  /** A molecule condensing out of the vapour. */
  settle: (t: number): number => spring(clamp(t, 0, 1) * 0.75),
  /** Molecules travelling to the cluster: fast out, long settle. */
  draw: bezier(0.42, 0, 0.16, 1),
  /** A bond closing. */
  close: snap,
  /** The meniscus forming and the mark resolving. */
  skin: bezier(0.7, 0, 0.2, 1),
  /** The held drop. */
  breathe,
  /** The fall: physical, not eased. */
  fall: fallProgress,
  /** The fall's speed at a moment: what the drop's stretch is read off. */
  fallSpeed,
  /** The crown rising, then gravity taking it. */
  lift: bezier(0.12, 0.62, 0.2, 1),
  /** Rings joining into the spiral. */
  shear: bezier(0.42, 0, 0.18, 1),
  /** The pool spinning up as one body. */
  spin: bezier(0.3, 0, 0.1, 1),
} as const;

/** The loop, beat by beat, in fractions of one 18-second cycle. */
export const BEATS = {
  vapour: 0,
  seed: 0.11,
  cohesion: 0.205,
  bond: 0.235,
  locked: 0.29,
  meniscus: 0.31,
  mark: 0.345,
  blade: 0.355,
  absorbed: 0.365,
  release: 0.408,
  impact: 0.458,
  crater: 0.462,
  crown: 0.472,
  jet: 0.487,
  capillary: 0.54,
  shear: 0.64,
  join: 0.735,
  spin: 0.78,
  unwind: 0.88,
  seam: 0.97,
} as const;

export type Beat = keyof typeof BEATS;

/** The colours of the water, as rgb triples so any alpha can be applied. */
export const ROLES = {
  /** Vapour, bonds, far rings. */
  air: "169,186,225",
  /** Oxygen cores, the moon on the water. */
  core: "236,231,217",
  /** Specular light, the crown's near lip. */
  light: "236,241,251",
  /** The icon's pink, in the caustic and the capillary crests. */
  rose: "244,148,190",
  /** The icon's cyan, deep in the pool. */
  cyan: "159,216,232",
  /** Registry names. */
  label: "141,138,162",
} as const;

export type Role = keyof typeof ROLES;

/** A role at an alpha, clamped: `rgba("air", 0.4)`. */
export function rgba(role: Role, alpha: number): string {
  return `rgba(${ROLES[role]},${clamp(alpha, 0, 1)})`;
}
