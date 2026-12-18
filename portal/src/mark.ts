/**
 * The drypt mark: the official two-tone droplet from
 * `assets/icons/drypt_background_icon.svg`.
 *
 * Inline SVG rather than an image file, so it stays crisp at any size and
 * costs no request. The geometry and both fills are the official ones: the
 * mark is drawn, not retraced.
 */

const SVG_NS = "http://www.w3.org/2000/svg";

/** The official 768-unit artboard. */
const VIEW = "0 0 768 768";

/** The two official fills, dark then light, and the pink field behind them. */
export const MARK_INK = "#6581b8";
export const MARK_LIGHT = "#9baad1";
export const MARK_PINK = "#f395be";

/** The inner blade, filled with the darker of the two blues. */
export const MARK_BLADE =
  "M387.739,280.945c-16.855,38.264-38.016,74.541-55.119,112.723 " +
  "c-20.25,45.346-35.407,94.584-31.1,144.072c4.265,49.487,31.142,99.223,76.239,120.011" +
  "c45.097,20.83,107.298,3.768,126.886-41.867c6.667-15.529,8.241-32.757,8.655-49.611 " +
  "c3.023-116.16-42.737-227.351-87.71-334.483C412.545,200.73,387.864,280.572,387.739,280.945z";

/** The outer droplet, filled with the lighter blue. */
export const MARK_DROPLET =
  "M504.6448162683431,615.8828512262631 C485.05705309937827,661.51861235142 " +
  "422.8565873915877,678.5802580715331 377.7591791653662,657.7501420588704 " +
  "C332.66177093914536,636.9614378076654 305.78553775382153,587.2259122983068 " +
  "301.5201263237933,537.7388573576873 C297.21330313230845,488.2518024170679 " +
  "312.3700078254187,439.01321804518835 332.6203591776886,393.66733925022805 " +
  "C349.72341665925825,355.48569518725674 370.8848267635733,319.2089921512881 " +
  "387.7394136764034,280.9445245654037 C387.86364896077293,280.5718187122943 " +
  "412.54505878889785,200.72994262399862 425.5897636477223,231.78876371643724 " +
  "C470.5629365895734,338.92099060462266 516.3229329991,450.11157011555343 " +
  "513.2998744127693,566.2715610012746 C512.8857567982034,583.1261479141048 " +
  "511.3121098628533,600.3534406800443 504.6448162683431,615.8828512262631 " +
  "M420.41329346564885,70.36571755866868 C401.5709420029029,25.47536813973049 " +
  "365.91541538878334,140.88994731923304 365.6669448200437,141.42830021816843 " +
  "C341.31682908357163,196.79582528562264 310.7549491286119,249.18170352820312 " +
  "286.07353930048714,304.42499331128715 C256.754012189225,369.9383999356051 " +
  "234.84719037869132,441.1252178794744 241.05895459717914,512.6433299149969 " +
  "C247.2293070542102,584.2028537119758 286.07353930048714,656.0522598391511 " +
  "351.25565183315206,686.1586104180882 C416.43776436581675,716.2649609970254 " +
  "506.342698488063,691.5835511689007 534.7097550858239,625.6146151685609 " +
  "C544.3172837437517,603.1694404590914 546.5949306238635,578.2809718236838 " +
  "547.2161070457124,553.8894443257554 C551.6057537601106,385.96475161930323 " +
  "485.42975895248765,225.24570540629668 420.41329346564885,70.36571755866868";

function path(d: string, fill: string): SVGPathElement {
  const node = document.createElementNS(SVG_NS, "path");
  node.setAttribute("d", d);
  node.setAttribute("fill", fill);
  return node;
}

/**
 * The official mark at `size` pixels, two-tone. Decorative by default: pass
 * `label` when the mark is the only name of the thing it stands for.
 */
export function dropletMark(size = 22, label?: string): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", VIEW);
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  if (label) {
    svg.setAttribute("role", "img");
    svg.setAttribute("aria-label", label);
  } else {
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("focusable", "false");
  }
  // The official paint order: blade first, then the ring over it.
  svg.append(path(MARK_BLADE, MARK_INK), path(MARK_DROPLET, MARK_LIGHT));
  return svg;
}
