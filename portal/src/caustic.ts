/**
 * The slow caustic field behind the molecular primer.
 *
 * A dozen soft lights drift and wrap across the section's box; nothing here is
 * a diagram, it is the light under the chemistry. The canvas caps device pixel
 * ratio at 2, pauses while hidden or off screen, and paints one still frame
 * under `prefers-reduced-motion`.
 */

const TAU = Math.PI * 2;

/** Icon pinks and blues, at alphas that read as light, not paint. */
const COLORS = ["rgba(244,148,190,0.5)", "rgba(159,216,232,0.45)", "rgba(107,132,189,0.55)"];

type Blob = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  radius: number;
  color: string;
  phase: number;
};

/** Deterministic uniform source, so a still frame is reproducible. */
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

export function mountCaustic(host: HTMLElement): () => void {
  const canvas = document.createElement("canvas");
  canvas.className = "wl-soup";
  canvas.setAttribute("aria-hidden", "true");
  host.prepend(canvas);

  const context = canvas.getContext("2d");
  if (!context) {
    canvas.remove();
    return () => undefined;
  }
  const ctx = context;
  const reduced =
    typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  let width = 0;
  let height = 0;
  let clock = 0;
  let frame = 0;
  let running = false;
  let last = 0;
  let blobs: Blob[] = [];
  const sprites = new Map<string, HTMLCanvasElement>();

  function sprite(color: string): HTMLCanvasElement {
    const cached = sprites.get(color);
    if (cached) return cached;
    const image = document.createElement("canvas");
    image.width = 64;
    image.height = 64;
    const paint = image.getContext("2d");
    if (paint) {
      const gradient = paint.createRadialGradient(32, 32, 0, 32, 32, 32);
      gradient.addColorStop(0, color);
      gradient.addColorStop(0.4, color);
      gradient.addColorStop(1, "rgba(0,0,0,0)");
      paint.fillStyle = gradient;
      paint.fillRect(0, 0, 64, 64);
    }
    sprites.set(color, image);
    return image;
  }

  function seed(): void {
    const random = mulberry(31);
    blobs = Array.from({ length: 14 }, (_, index) => ({
      x: random(),
      y: random(),
      vx: (random() - 0.5) * 0.00002,
      vy: (random() - 0.5) * 0.000015,
      radius: 0.18 + random() * 0.32,
      color: COLORS[index % COLORS.length],
      phase: random() * TAU,
    }));
  }

  function draw(): void {
    ctx.clearRect(0, 0, width, height);
    const size = Math.min(width, height);
    ctx.save();
    ctx.globalCompositeOperation = "lighter";
    for (const blob of blobs) {
      const x = ((((blob.x + clock * blob.vx) % 1) + 1) % 1) * width;
      const y = ((((blob.y + clock * blob.vy) % 1) + 1) % 1) * height;
      const radius = blob.radius * size * (0.85 + 0.15 * Math.sin(clock * 0.0004 + blob.phase));
      const alpha = 0.2 + 0.07 * Math.sin(clock * 0.0005 + blob.phase);
      ctx.globalAlpha = alpha;
      ctx.drawImage(sprite(blob.color), x - radius, y - radius, radius * 2, radius * 2);
    }
    ctx.restore();
  }

  function measure(): void {
    const box = host.getBoundingClientRect();
    if (box.width < 1 || box.height < 1) return;
    if (Math.round(box.width) === width && Math.round(box.height) === height) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    width = Math.round(box.width);
    height = Math.round(box.height);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    canvas.style.width = `${width}px`;
    canvas.style.height = `${height}px`;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    if (blobs.length === 0) seed();
    draw();
  }

  function tick(now: number): void {
    if (!running) return;
    const delta = Math.min(now - last, 64) || 16;
    last = now;
    clock += delta;
    draw();
    frame = requestAnimationFrame(tick);
  }

  function start(): void {
    if (running || reduced) return;
    running = true;
    last = performance.now();
    frame = requestAnimationFrame(tick);
  }

  function stop(): void {
    running = false;
    cancelAnimationFrame(frame);
  }

  const onVisibility = (): void => {
    if (document.hidden) stop();
    else if (visible) start();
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
  intersection?.observe(host);

  const observer =
    typeof ResizeObserver === "function" ? new ResizeObserver(() => measure()) : null;
  if (observer) observer.observe(host);
  else window.addEventListener("resize", measure);

  document.addEventListener("visibilitychange", onVisibility);
  measure();
  start();

  return () => {
    stop();
    observer?.disconnect();
    intersection?.disconnect();
    if (!observer) window.removeEventListener("resize", measure);
    document.removeEventListener("visibilitychange", onVisibility);
    canvas.remove();
  };
}
