/**
 * One width source for the whole portal.
 *
 * The shell keys its layout bands off a single rAF-throttled listener instead
 * of each component duplicating a resize handler with its own magic number.
 * Components that only care about their own box use container queries; this
 * exists for the page-level bands, where a sidebar becomes a bottom bar and a
 * card grid gains columns.
 */

export type WidthBand = "narrow" | "mid" | "regular" | "wide";

/** The bands the shell lays out for. 360px is the supported floor. */
export const BAND_EDGES = { narrow: 640, mid: 860, regular: 1240 } as const;

/** The band a viewport width falls in: narrow phones, mid tablets, regular laptops, wide desktops. */
export function bandFor(width: number): WidthBand {
  if (width <= BAND_EDGES.narrow) return "narrow";
  if (width <= BAND_EDGES.mid) return "mid";
  if (width <= BAND_EDGES.regular) return "regular";
  return "wide";
}

/** The band of the window as it is right now. */
export function currentBand(): WidthBand {
  return bandFor(window.innerWidth);
}

/**
 * Publishes the current band immediately and on every real change; returns
 * the unsubscribe. Resizes are coalesced into one animation frame, and a
 * resize that stays inside the same band notifies nobody.
 */
export function watchWidth(onChange: (band: WidthBand) => void): () => void {
  let frame = 0;
  let last = currentBand();
  const apply = (): void => {
    frame = 0;
    const band = currentBand();
    if (band === last) return;
    last = band;
    onChange(band);
  };
  const onResize = (): void => {
    if (frame) return;
    frame = requestAnimationFrame(apply);
  };
  onChange(last);
  window.addEventListener("resize", onResize);
  return () => {
    window.removeEventListener("resize", onResize);
    if (frame) cancelAnimationFrame(frame);
  };
}
