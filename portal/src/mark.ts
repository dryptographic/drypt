/**
 * The drypt mark, traced from assets/icons/drypt-icon.png: a droplet ring.
 *
 * Inline SVG rather than an image file, so it inherits `currentColor`, stays
 * crisp at any size, and costs no request.
 */

const SVG_NS = "http://www.w3.org/2000/svg";

/** Outer contour plus the teardrop hole, both stroked. */
const DROPLET = [
  "M12 2C10.2 6.4 7.4 10.2 7.4 14.6C7.4 18.4 9.5 21.6 12 21.6",
  "C14.5 21.6 16.6 18.4 16.6 14.6C16.6 10.2 13.8 6.4 12 2Z",
  "M12 8.6C10.8 11 9.8 12.8 9.8 14.8C9.8 16.9 10.8 18.4 12 18.4",
  "C13.2 18.4 14.2 16.9 14.2 14.8C14.2 12.8 13.2 11 12 8.6Z",
].join("");

export function dropletMark(size = 22): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.5");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("focusable", "false");
  const path = document.createElementNS(SVG_NS, "path");
  path.setAttribute("d", DROPLET);
  svg.append(path);
  return svg;
}
