import "./styles.css";
import { desktopSettings, isDesktop, nodeToken } from "./desktop";
import { mountTitlebar } from "./titlebar";
import { setAuthToken, setEndpoint, setTransport } from "./rpc";
import { loadWasmNode } from "./wasm";
import { mountAssets } from "./screens/assets";
import { mountCloud } from "./screens/cloud";
import { mountHome } from "./screens/home";
import { mountTrade } from "./screens/trade";
import { mountVault } from "./screens/vault";
import { mountWallet } from "./screens/wallet";
import { mountNodeStatus } from "./node-status";
import { dropletMark } from "./mark";
import { mountHelp } from "./help";
import { mountOnboarding, needsOnboarding } from "./onboarding";
import { mountVaultGate } from "./vault-gate";
import { createIdleLock, IDLE_MS, lockNow } from "./lock";
import { el } from "./ui";

type Screen = {
  id: string;
  label: string;
  mount: (root: HTMLElement) => () => void;
};

const screens: Screen[] = [
  { id: "home", label: "Home", mount: mountHome },
  { id: "wallet", label: "Wallet", mount: mountWallet },
  { id: "assets", label: "Create", mount: mountAssets },
  { id: "vault", label: "Stable", mount: mountVault },
  { id: "market", label: "Market", mount: mountTrade },
  { id: "cloud", label: "Network", mount: mountCloud },
];

const app = document.querySelector<HTMLDivElement>("#app");
if (!app) throw new Error("#app is missing from index.html");
const root: HTMLDivElement = app;

let booted = false;

/** Last-resort surface: the webview must never sit white and silent. */
function bootFailure(error: unknown): void {
  const detail = error instanceof Error ? error.message : String(error);
  root.replaceChildren(
    el(
      "div",
      { class: "shell" },
      el(
        "header",
        { class: "bar" },
        el(
          "span",
          { class: "brand" },
          el("span", { class: "mark", "aria-hidden": "true" }, dropletMark()),
          "drypt",
        ),
      ),
      el(
        "main",
        { class: "screen" },
        el(
          "div",
          { class: "notice notice-error", role: "alert" },
          el("strong", {}, "The portal did not boot"),
          el("span", {}, detail),
          el("span", {}, "Open devtools (⌥⌘I) for the full stack."),
        ),
      ),
    ),
  );
}

// Registered before the first DOM mutation: a synchronous failure while
// mounting must paint the failure surface, never leave an empty document.
window.addEventListener("error", (event) => {
  if (!booted) bootFailure(event.error ?? event.message);
});
window.addEventListener("unhandledrejection", (event) => {
  if (!booted) bootFailure(event.reason);
});

const tabs = el("nav", { class: "tabs", "aria-label": "Screens" });
const tabLinks = new Map<string, HTMLAnchorElement>();
for (const screen of screens) {
  const link = el("a", { class: "tab", href: `#/${screen.id}` }, screen.label);
  tabLinks.set(screen.id, link);
  tabs.append(link);
}

const screenRoot = el("main", { id: "screen", class: "screen" });
const nodeHost = el("div", { class: "node-host" });
const helpHost = el("div", { class: "help-host" });
const lockButton = el(
  "button",
  { class: "help-summary lock-button", type: "button", "aria-label": "Lock the vault", title: "Lock" },
  "lock",
);
lockButton.addEventListener("click", lockNow);

const shell = el(
  "div",
  { class: "shell" },
  el(
    "header",
    { class: "bar" },
    el(
      "a",
      { class: "brand", href: "#/home" },
      el("span", { class: "mark", "aria-hidden": "true" }, dropletMark()),
      "drypt",
    ),
    tabs,
    nodeHost,
    helpHost,
    lockButton,
    el("span", { class: "badge" }, "drypt/0"),
  ),
  screenRoot,
  el(
    "footer",
    { class: "foot" },
    `post-quantum monetary substrate · local node · v${__APP_VERSION__} · unaudited devnet`,
  ),
);

// The static fallback from index.html stays until the shell is ready, so a
// failure in between leaves a readable surface instead of a blank document.
try {
  root.replaceChildren();
  mountTitlebar();
  app.append(shell);
  mountHelp(helpHost, { onReplay: showTour });
} catch (error) {
  bootFailure(error);
}

let cleanup: (() => void) | null = null;

function active(): string {
  // A hash may carry a query (`#/market?asset=<id>`), so route on its path.
  const id = location.hash.replace(/^#\/?/, "").split("?")[0];
  // `trade` was the Market's old id; keep its links working.
  const canonical = id === "trade" ? "market" : id;
  return screens.some((screen) => screen.id === canonical) ? canonical : "home";
}

function render(): void {
  cleanup?.();
  cleanup = null;
  const id = active();
  for (const [screenId, link] of tabLinks) {
    if (screenId === id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  screenRoot.replaceChildren();
  screenRoot.dataset.screen = id;
  const screen = screens.find((candidate) => candidate.id === id);
  if (!screen) return;
  try {
    cleanup = screen.mount(screenRoot);
  } catch (error) {
    screenRoot.replaceChildren(
      el(
        "div",
        { class: "notice notice-error", role: "alert" },
        el("strong", {}, "This screen failed to mount"),
        el("span", {}, error instanceof Error ? error.message : String(error)),
      ),
    );
  }
}

window.addEventListener("hashchange", () => {
  if (booted) render();
});

/** Opens the first-run tour over the shell; Help replays it on demand. */
function showTour(): void {
  const overlay = mountOnboarding({
    onClose: (destination) => {
      overlay.remove();
      if (destination) location.hash = `#/${destination}`;
    },
  });
  document.body.append(overlay);
}

/** Locks the vault after five idle minutes, and whenever the window hides. */
function armAutoLock(): void {
  const idle = createIdleLock(IDLE_MS, lockNow);
  for (const type of ["pointerdown", "keydown", "wheel", "touchstart"] as const) {
    window.addEventListener(type, idle.touch, { passive: true });
  }
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && isDesktop()) {
      idle.stop();
      lockNow();
    }
  });
}

/**
 * In the desktop shell the stored node endpoint replaces the build default.
 * With `VITE_DRYPT_TRANSPORT=wasm` the node runs in the page instead; if the
 * wasm bundle is missing the portal falls back to HTTP rather than failing.
 */
async function boot(): Promise<void> {
  // The desktop sidecar is spawned with a per-launch bearer token; send it
  // before the first request, or every node call would be a 401.
  try {
    const token = await nodeToken();
    if (token) setAuthToken(token);
  } catch (error) {
    console.error("drypt: node token", error);
  }
  try {
    const settings = await desktopSettings();
    if (settings) setEndpoint(settings.node_endpoint);
    if (import.meta.env.VITE_DRYPT_TRANSPORT === "wasm") {
      try {
        if (await loadWasmNode()) setTransport("wasm");
      } catch {
        // Keep HTTP: the in-page node is an optimization, not a requirement.
      }
    }
  } catch (error) {
    console.error("drypt: boot", error);
  }
  // Nothing renders before the vault unlocks: every screen reads custody.
  await mountVaultGate();
  mountNodeStatus(nodeHost);
  booted = true;
  render();
  if (needsOnboarding()) showTour();
  armAutoLock();
  window.dispatchEvent(new Event("drypt:booted"));
}

void boot().catch(bootFailure);
