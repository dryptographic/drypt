/**
 * Swipe navigation: a trackpad or touch gesture travels between the screens
 * you visited, the way a native app does.
 *
 * Wheel deltas accumulate on the horizontal axis only (a vertical scroll
 * keeps scrolling), a gesture commits once past a threshold and then cools
 * down so its momentum tail cannot fire twice, and horizontal scrollers keep
 * their gesture (the scroll trap). Touch drags start at a screen edge and
 * report their progress while they travel. Subscribers draw the progress;
 * this module owns only the gesture.
 */

export type SwipeDirection = "back" | "forward";

export type SwipeProgress = { direction: SwipeDirection; progress: number } | null;

/** Accumulated horizontal distance that commits a wheel gesture. */
export const COMMIT_PX = 140;
/** After a commit, ignore the rest of the momentum for this long. */
export const COOLDOWN_MS = 420;
/** A quiet gap this long ends the gesture and clears its indicator. */
export const RESET_MS = 160;
/** How close to an edge a touch drag must start. */
export const EDGE_PX = 32;
/** Travel that commits a touch drag. */
export const DRAG_COMMIT_PX = 72;

export type SwipeOptions = {
  onSwipe: (direction: SwipeDirection) => void;
  /** Whether a move is possible; a gesture with nowhere to go stays quiet. */
  canSwipe?: (direction: SwipeDirection) => boolean;
  /** Test seams: the clock, the scroll-trap probe and the viewport width. */
  now?: () => number;
  trap?: (target: EventTarget | null) => boolean;
  viewport?: () => number;
};

export type SwipeTarget = {
  addEventListener(
    type: string,
    listener: (event: Event) => void,
    options?: AddEventListenerOptions,
  ): void;
  removeEventListener(type: string, listener: (event: Event) => void): void;
};

export type SwipeNav = {
  /** The gesture in flight, or null when none is. */
  progress(): SwipeProgress;
  /** Calls the listener now and on every change; returns an unsubscribe. */
  subscribe(listener: (progress: SwipeProgress) => void): () => void;
  /** Detaches every listener and clears the indicator. */
  stop(): void;
};

export function createSwipeNav(options: SwipeOptions, target: SwipeTarget): SwipeNav {
  const now = options.now ?? (() => Date.now());
  const trap = options.trap ?? scrollTrap;
  const viewport = options.viewport ?? (() => window.innerWidth);
  const canSwipe = options.canSwipe ?? (() => true);
  const listeners = new Set<(progress: SwipeProgress) => void>();

  let current: SwipeProgress = null;
  let accumulated = 0;
  let side: SwipeDirection | null = null;
  let fired = false;
  let cooldownUntil = 0;
  let resetTimer: ReturnType<typeof setTimeout> | null = null;
  let touch: { x: number; y: number; direction: SwipeDirection } | null = null;

  function publish(next: SwipeProgress): void {
    current = next;
    for (const listener of listeners) listener(next);
  }

  function settle(): void {
    if (resetTimer !== null) {
      clearTimeout(resetTimer);
      resetTimer = null;
    }
    accumulated = 0;
    side = null;
    fired = false;
    if (current !== null) publish(null);
  }

  function scheduleReset(): void {
    if (resetTimer !== null) clearTimeout(resetTimer);
    resetTimer = setTimeout(settle, RESET_MS);
  }

  function onWheel(event: Event): void {
    const wheel = event as WheelEvent;
    const at = now();
    if (at < cooldownUntil) return;
    // The cooldown is over: whatever was committed is settled, so the next
    // gesture accumulates from zero instead of inheriting the last one.
    if (fired) settle();
    if (trap(wheel.target)) return;
    // Horizontal intent only: a vertical scroll keeps scrolling the page.
    if (Math.abs(wheel.deltaX) <= Math.abs(wheel.deltaY)) {
      if (accumulated !== 0) settle();
      return;
    }
    const direction: SwipeDirection = wheel.deltaX > 0 ? "back" : "forward";
    if (direction !== side) {
      accumulated = 0;
      side = direction;
      fired = false;
    }
    accumulated += Math.abs(wheel.deltaX);
    const progress = Math.min(1, accumulated / COMMIT_PX);
    publish({ direction, progress });
    if (!fired && progress >= 1 && canSwipe(direction)) {
      fired = true;
      cooldownUntil = at + COOLDOWN_MS;
      options.onSwipe(direction);
    }
    scheduleReset();
  }

  function onTouchStart(event: Event): void {
    const start = (event as TouchEvent).touches[0];
    if (!start || now() < cooldownUntil || trap(event.target)) return;
    const width = viewport();
    const direction: SwipeDirection | null =
      start.clientX <= EDGE_PX ? "back" : start.clientX >= width - EDGE_PX ? "forward" : null;
    touch = direction ? { x: start.clientX, y: start.clientY, direction } : null;
  }

  function onTouchMove(event: Event): void {
    if (!touch) return;
    const point = (event as TouchEvent).touches[0];
    if (!point) return;
    const dx = point.clientX - touch.x;
    const dy = point.clientY - touch.y;
    // A vertical drag is a scroll, not a swipe.
    if (Math.abs(dy) > Math.abs(dx)) return;
    // Back starts at the left edge (drag right); forward at the right edge.
    const travel = touch.direction === "back" ? dx : -dx;
    publish({ direction: touch.direction, progress: Math.min(1, Math.max(0, travel / DRAG_COMMIT_PX)) });
  }

  function onTouchEnd(): void {
    const gesture = touch;
    touch = null;
    if (!gesture) return;
    if (current && current.direction === gesture.direction && current.progress >= 1) {
      cooldownUntil = now() + COOLDOWN_MS;
      options.onSwipe(gesture.direction);
    }
    settle();
  }

  target.addEventListener("wheel", onWheel, { passive: true });
  target.addEventListener("touchstart", onTouchStart, { passive: true });
  target.addEventListener("touchmove", onTouchMove, { passive: true });
  target.addEventListener("touchend", onTouchEnd, { passive: true });
  target.addEventListener("touchcancel", onTouchEnd, { passive: true });

  return {
    progress: () => current,
    subscribe(listener) {
      listeners.add(listener);
      listener(current);
      return () => {
        listeners.delete(listener);
      };
    },
    stop() {
      target.removeEventListener("wheel", onWheel);
      target.removeEventListener("touchstart", onTouchStart);
      target.removeEventListener("touchmove", onTouchMove);
      target.removeEventListener("touchend", onTouchEnd);
      target.removeEventListener("touchcancel", onTouchEnd);
      settle();
      listeners.clear();
    },
  };
}

/** True when the gesture started inside something that scrolls sideways. */
function scrollTrap(target: EventTarget | null): boolean {
  // Outside a browser (tests, a worker) there is nothing to trap.
  if (typeof Element !== "function" || !(target instanceof Element)) return false;
  let node: Element | null = target;
  while (node && node !== document.body) {
    const style = getComputedStyle(node);
    if (/(auto|scroll)/.test(style.overflowX) && node.scrollWidth > node.clientWidth + 1) return true;
    node = node.parentElement;
  }
  return false;
}
