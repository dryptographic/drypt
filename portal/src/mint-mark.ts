/**
 * The official mint mark: a logo sealed to an asset id, and the scannable
 * code that names the asset.
 *
 * The image is encrypted with AES-GCM under a key derived from the asset id,
 * so the node stores ciphertext and any client that knows the id can show the
 * mark - it is a public identity, not a secret. The code is a QR at error
 * correction H with the logo in its center. It carries plain text
 * (`drypt asset <id>`): a phone camera shows that verbatim, while a
 * `drypt://` scheme is rejected as unusable until a drypt app is installed.
 */

import { encodeQr, qrPath } from "./qr.ts";

/** Largest sealed mark the node accepts, in bytes. */
export const MAX_MARK_BYTES = 64 * 1024;
/** Largest source image accepted before it is shrunk. */
export const MAX_MARK_FILE = 4 * 1024 * 1024;

const ASSET_ID = /^[0-9a-f]{64}$/;
const HEX = /^([0-9a-f]{2})+$/;
const NONCE_BYTES = 12;
const SVG_NS = "http://www.w3.org/2000/svg";

/** Canonical lower-case asset id, or a refusal. */
export function normalizeAssetId(id: string): string {
  const normalized = id.trim().toLowerCase();
  if (!ASSET_ID.test(normalized)) throw new Error("An asset id is 32 bytes of hex.");
  return normalized;
}

/** The deep link, for copy controls and a future app that registers it. */
export function assetLink(id: string): string {
  return `drypt://asset/${normalizeAssetId(id)}`;
}

/** What the mark's QR carries: plain text every camera can display. */
export function assetScanText(id: string): string {
  return `drypt asset ${normalizeAssetId(id)}`;
}

/** The in-app link, for pasting into this portal. */
export function inAppLink(id: string): string {
  return `#/market?asset=${normalizeAssetId(id)}`;
}

function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function fromHex(raw: string): Uint8Array {
  if (!HEX.test(raw)) throw new Error("not hex");
  const bytes = new Uint8Array(raw.length / 2);
  for (let i = 0; i < bytes.length; i += 1) bytes[i] = Number.parseInt(raw.slice(i * 2, i * 2 + 2), 16);
  return bytes;
}

/** The AES-GCM key for one asset's mark: public to anyone who knows the id. */
async function markKey(asset: string): Promise<CryptoKey> {
  const material = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(`drypt/asset/mark/v0:${normalizeAssetId(asset)}`),
  );
  return crypto.subtle.importKey("raw", material, "AES-GCM", false, ["encrypt", "decrypt"]);
}

/** Seals image bytes to an asset id: hex nonce || ciphertext. */
export async function sealMark(asset: string, image: Uint8Array): Promise<string> {
  const nonce = crypto.getRandomValues(new Uint8Array(NONCE_BYTES));
  // Copy into an ArrayBuffer-backed view: the DOM types refuse a view that
  // might be backed by a SharedArrayBuffer, and File/Blob bytes never are.
  const data = new Uint8Array(image.length);
  data.set(image);
  const sealed = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv: nonce },
    await markKey(asset),
    data,
  );
  const out = new Uint8Array(nonce.length + sealed.byteLength);
  out.set(nonce);
  out.set(new Uint8Array(sealed), nonce.length);
  return toHex(out);
}

/** Opens a sealed mark, or null when it is malformed or for another asset. */
export async function openMark(asset: string, sealedHex: string): Promise<Uint8Array | null> {
  try {
    const raw = fromHex(sealedHex.toLowerCase());
    if (raw.length <= NONCE_BYTES) return null;
    const opened = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: raw.slice(0, NONCE_BYTES) },
      await markKey(asset),
      raw.slice(NONCE_BYTES),
    );
    return new Uint8Array(opened);
  } catch {
    return null;
  }
}

export type MarkImage = {
  /** A PNG data URL the mark can render. */
  dataUrl: string;
  /** The exact bytes that get sealed. */
  bytes: Uint8Array;
};

function blobToDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error("Could not read the image."));
    reader.readAsDataURL(blob);
  });
}

/**
 * Reads a picked file into a square PNG, shrinking until it fits the node's
 * sealed-mark budget. Centre-crops so a wide logo keeps its middle.
 */
export async function readMarkFile(file: File, maxBytes = MAX_MARK_BYTES): Promise<MarkImage> {
  if (!file.type.startsWith("image/")) throw new Error("Choose an image file.");
  if (file.size > MAX_MARK_FILE) throw new Error("The image is larger than 4 MB.");
  const bitmap = await createImageBitmap(file);
  try {
    for (const edge of [192, 160, 128, 96, 64]) {
      const canvas = document.createElement("canvas");
      canvas.width = edge;
      canvas.height = edge;
      const context = canvas.getContext("2d");
      if (!context) throw new Error("This window cannot draw the image.");
      const scale = Math.max(edge / bitmap.width, edge / bitmap.height);
      const width = bitmap.width * scale;
      const height = bitmap.height * scale;
      context.drawImage(bitmap, (edge - width) / 2, (edge - height) / 2, width, height);
      const blob = await new Promise<Blob | null>((resolve) =>
        canvas.toBlob(resolve, "image/png"),
      );
      if (!blob) continue;
      if (blob.size <= maxBytes) {
        return {
          dataUrl: await blobToDataUrl(blob),
          bytes: new Uint8Array(await blob.arrayBuffer()),
        };
      }
    }
    throw new Error("The image is still too large after shrinking. Choose a simpler logo.");
  } finally {
    bitmap.close();
  }
}

export type MintMarkOptions = {
  link: string;
  /** What the QR encodes; defaults to the link. */
  scan?: string;
  /** A PNG data URL to set in the center, or null for a plain code. */
  logo?: string | null;
  /** Accessible name; defaults to the link. */
  label?: string;
};

let clipCounter = 0;

/**
 * The mark as an SVG element: quiet zone, QR at H, and - when there is a logo -
 * a round white badge holding it in the center.
 */
export function mintMarkSvg(options: MintMarkOptions): SVGSVGElement {
  const code = encodeQr(options.scan ?? options.link, "H");
  const quiet = 4;
  const total = code.size + quiet * 2;

  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", `0 0 ${total} ${total}`);
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", options.label ?? `Mint mark for ${options.link}`);
  svg.setAttribute("shape-rendering", "crispEdges");

  const background = document.createElementNS(SVG_NS, "rect");
  background.setAttribute("width", String(total));
  background.setAttribute("height", String(total));
  background.setAttribute("fill", "#f7f5fb");
  svg.append(background);

  const path = document.createElementNS(SVG_NS, "path");
  path.setAttribute("d", qrPath(code));
  path.setAttribute("transform", `translate(${quiet} ${quiet})`);
  path.setAttribute("fill", "#0a0814");
  svg.append(path);

  if (options.logo) {
    const center = total / 2;
    const radius = total * 0.115;
    const badge = document.createElementNS(SVG_NS, "circle");
    badge.setAttribute("cx", String(center));
    badge.setAttribute("cy", String(center));
    badge.setAttribute("r", String(radius * 1.16));
    badge.setAttribute("fill", "#f7f5fb");
    svg.append(badge);

    const clipId = `mint-mark-clip-${(clipCounter += 1)}`;
    const defs = document.createElementNS(SVG_NS, "defs");
    const clip = document.createElementNS(SVG_NS, "clipPath");
    clip.setAttribute("id", clipId);
    const circle = document.createElementNS(SVG_NS, "circle");
    circle.setAttribute("cx", String(center));
    circle.setAttribute("cy", String(center));
    circle.setAttribute("r", String(radius));
    clip.append(circle);
    defs.append(clip);
    svg.append(defs);

    const image = document.createElementNS(SVG_NS, "image");
    image.setAttribute("href", options.logo);
    image.setAttribute("x", String(center - radius));
    image.setAttribute("y", String(center - radius));
    image.setAttribute("width", String(radius * 2));
    image.setAttribute("height", String(radius * 2));
    image.setAttribute("clip-path", `url(#${clipId})`);
    image.setAttribute("preserveAspectRatio", "xMidYMid slice");
    svg.append(image);
  }
  return svg;
}

/**
 * Saves the mark as a 1024px PNG, so the user can keep or share it. Resolves
 * false when the window cannot rasterize it.
 */
export async function downloadMintMark(options: MintMarkOptions, name: string): Promise<boolean> {
  const svg = mintMarkSvg(options);
  const source = new XMLSerializer().serializeToString(svg);
  const url = URL.createObjectURL(new Blob([source], { type: "image/svg+xml" }));
  try {
    const image = new Image();
    await new Promise<void>((resolve, reject) => {
      image.onload = () => resolve();
      image.onerror = () => reject(new Error("Could not draw the mint mark."));
      image.src = url;
    });
    const canvas = document.createElement("canvas");
    canvas.width = 1024;
    canvas.height = 1024;
    const context = canvas.getContext("2d");
    if (!context) return false;
    context.drawImage(image, 0, 0, 1024, 1024);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
    if (!blob) return false;
    const link = document.createElement("a");
    link.href = URL.createObjectURL(blob);
    link.download = name;
    link.click();
    window.setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    return true;
  } finally {
    URL.revokeObjectURL(url);
  }
}
