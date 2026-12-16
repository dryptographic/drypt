/**
 * The swipe indicator: a 2px sliver at the edge the gesture is heading for,
 * brightening with its progress. Decorative only: it never takes a pointer,
 * never shifts layout, and is hidden from assistive technology, which hears
 * the screen change itself.
 */

import type { SwipeNav } from "./swipe-nav.ts";

export function mountSwipeIndicator(host: HTMLElement, nav: SwipeNav): () => void {
  const back = document.createElement("div");
  back.className = "swipe-edge swipe-edge-back";
  back.setAttribute("aria-hidden", "true");
  const forward = document.createElement("div");
  forward.className = "swipe-edge swipe-edge-forward";
  forward.setAttribute("aria-hidden", "true");
  host.append(back, forward);

  const unsubscribe = nav.subscribe((progress) => {
    const at = progress?.direction ?? null;
    // Restraint: a quarter-lit sliver at the start, fully lit at the commit.
    const opacity = progress ? 0.25 + 0.75 * progress.progress : 0;
    back.style.opacity = at === "back" ? String(opacity) : "0";
    forward.style.opacity = at === "forward" ? String(opacity) : "0";
  });

  return () => {
    unsubscribe();
    back.remove();
    forward.remove();
  };
}
