import "./styles.css";
import "./screens/welcome.css";
import { desktopSettings, nodeToken } from "./desktop";
import { mountTitlebar } from "./titlebar";
import { setAuthToken, setEndpoint, setTransport } from "./rpc";
import { loadWasmNode } from "./wasm";
import { mountAssets } from "./screens/assets";
import { mountCloud } from "./screens/cloud";
import { mountWelcome } from "./screens/welcome";
import { mountHome } from "./screens/home";
import { mountSettings } from "./screens/settings";
import { mountTrade } from "./screens/trade";
import { mountVault } from "./screens/vault";
import { mountWallet } from "./screens/wallet";
import { mountNodeStatus } from "./node-status";
import { mountProfileChip } from "./profile-chip";
import { dropletMark } from "./mark";
import { mountHelp } from "./help";
import { mountOnboarding, needsOnboarding } from "./onboarding";
import { mountVaultGate } from "./vault-gate";
import { mountIdentityGate } from "./identity-gate";
import { createIdleLock, idleMsFor, lockNow, type IdleLock } from "./lock";
import { mountPalette } from "./palette";
import { loadSettings, subscribeSettings } from "./settings";
import { el } from "./ui";

type Screen = {
  id: string;
  label: string;
  group: string;
  mount: (root: HTMLElement) => () => void;
};

const screens: Screen[] = [
  { id: "welcome", label: "Welcome", group: "Start", mount: mountWelcome },
  { id: "home", label: "Home", group: "Start", mount: mountHome },
  { id: "wallet", label: "Wallet", group: "Money", mount: mountWallet },
  { id: "create", label: "Create", group: "Money", mount: mountAssets },
  { id: "market", label: "Market", group: "Trade", mount: mountTrade },
  { id: "stable", label: "Stable", group: "Trade", mount: mountVault },
  { id: "network", label: "Network", group: "Network", mount: mountCloud },
  { id: "settings", label: "Settings", group: "System", mount: mountSettings },
];

/** Old route ids stay working: links in notes, docs and bookmarks outlive a rename. */
const ALIASES: Record<string, string> = {
  assets: "create",
  trade: "market",
  vault: "stable",
  cloud: "network",
};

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

// A custody write can fail after any screen has changed notes; the banner
// stays until dismissed so the failure cannot scroll away with the screen.
const bannerText = el("span", {});
const bannerHost = el(
  "div",
  { class: "custody-banner", role: "alert", hidden: "" },
  el("strong", {}, "The encrypted vault did not save"),
  bannerText,
);
const bannerDismiss = el("button", { class: "copy", type: "button" }, "dismiss");
bannerDismiss.addEventListener("click", () => {
  bannerHost.hidden = true;
});
bannerHost.append(bannerDismiss);
window.addEventListener("drypt:custody-error", (event) => {
  const detail = event instanceof CustomEvent ? String(event.detail ?? "") : "";
  bannerText.textContent = detail || "The last change is only in memory.";
  bannerHost.hidden = false;
});

const rail = el("nav", { class: "rail", "aria-label": "Screens" });
const railLinks = new Map<string, HTMLAnchorElement>();
const railGroups = new Map<string, HTMLElement>();
for (const screen of screens) {
  let group = railGroups.get(screen.group);
  if (!group) {
    group = el("div", { class: "rail-group" }, el("p", { class: "rail-label" }, screen.group));
    railGroups.set(screen.group, group);
    rail.append(group);
  }
  const number = String(screens.indexOf(screen) + 1).padStart(2, "0");
  const link = el(
    "a",
    { class: "rail-link", href: `#/${screen.id}` },
    el("span", { class: "rail-index", "aria-hidden": "true" }, number),
    screen.label,
  );
  railLinks.set(screen.id, link);
  group.append(link);
}

const screenRoot = el("main", { id: "screen", class: "screen", tabindex: "-1" });
const profileHost = el("div", { class: "profile-host" });
const nodeHost = el("div", { class: "node-host" });
const helpHost = el("div", { class: "help-host" });
const lockButton = el(
  "button",
  { class: "help-summary lock-button", type: "button", "aria-label": "Lock the vault", title: "Lock" },
  "lock",
);
lockButton.addEventListener("click", lockNow);

const palette = mountPalette(
  [
    ...screens.map((screen) => ({
      id: `screen:${screen.id}`,
      label: screen.label,
      group: screen.group,
    })),
    { id: "action:lock", label: "Lock the vault", group: "Action" },
  ],
  (item) => {
    if (item.id === "action:lock") lockNow();
    else if (item.id.startsWith("screen:")) location.hash = `#/${item.id.slice("screen:".length)}`;
  },
);

// Keyboard users land on the screen, not the header: a real button, because
// a hash link would go through the router and navigate.
const skip = el("button", { class: "skip-link", type: "button" }, "Skip to content");
skip.addEventListener("click", () => {
  screenRoot.focus();
});

const shell = el(
  "div",
  { class: "shell" },
  skip,
  bannerHost,
  el(
    "header",
    { class: "bar" },
    el(
      "a",
      { class: "brand", href: "#/home" },
      el("span", { class: "mark", "aria-hidden": "true" }, dropletMark()),
      "drypt",
    ),
    el(
      "button",
      { class: "palette-trigger", type: "button", "aria-label": "Open the command palette" },
      el("span", {}, "Jump to…"),
      el("kbd", {}, "⌘K"),
    ),
    profileHost,
    nodeHost,
    helpHost,
    lockButton,
  ),
  el("div", { class: "shell-body" }, rail, screenRoot),
  el(
    "footer",
    { class: "foot" },
    el("span", {}, "post-quantum monetary substrate"),
    el("span", { class: "foot-state" }, `local node · v${__APP_VERSION__} · unaudited devnet`),
  ),
  palette.element,
);

// The static fallback from index.html stays until the shell is ready, so a
// failure in between leaves a readable surface instead of a blank document.
try {
  root.replaceChildren();
  mountTitlebar();
  app.append(shell);
  mountHelp(helpHost, { onReplay: showTour });
  document.querySelector<HTMLButtonElement>(".palette-trigger")?.addEventListener("click", palette.open);
} catch (error) {
  bootFailure(error);
}

let cleanup: (() => void) | null = null;

function active(): string {
  // A hash may carry a query (`#/market?asset=<id>`), so route on its path.
  const id = location.hash.replace(/^#\/?/, "").split("?")[0];
  // The empty hash is the launch landing; an unknown route still falls to Home.
  if (!id) return "welcome";
  const canonical = ALIASES[id] ?? id;
  return screens.some((screen) => screen.id === canonical) ? canonical : "home";
}

function render(): void {
  cleanup?.();
  cleanup = null;
  const id = active();
  for (const [screenId, link] of railLinks) {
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

document.addEventListener("keydown", (event) => {
  if (!booted) return;
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    palette.open();
  }
});

/** Opens the first-run tour over the shell; Help replays it on demand. */
function showTour(): void {
  const restore = document.activeElement;
  const host = document.querySelector<HTMLElement>("#app");
  const hostWasInert = host?.hasAttribute("inert") ?? false;
  // The tour is modal: the shell behind it must not be tabbable or readable.
  host?.setAttribute("inert", "");
  const overlay = mountOnboarding({
    onClose: (destination) => {
      overlay.remove();
      if (host && !hostWasInert) host.removeAttribute("inert");
      if (restore instanceof HTMLElement) restore.focus();
      if (destination) location.hash = `#/${ALIASES[destination] ?? destination}`;
    },
  });
  document.body.append(overlay);
}

let idle: IdleLock | null = null;

/** Re-arms the idle timer from the current settings; safe to call again. */
function armIdle(): void {
  idle?.stop();
  idle = null;
  const idleMs = idleMsFor(loadSettings().idleMinutes);
  if (idleMs === null) return;
  idle = createIdleLock(idleMs, lockNow);
}

subscribeSettings(armIdle);

/** Locks after the configured idle time, and whenever the window hides. */
function armAutoLock(): void {
  armIdle();
  for (const type of ["pointerdown", "keydown", "wheel", "touchstart"] as const) {
    window.addEventListener(
      type,
      () => {
        idle?.touch();
      },
      { passive: true },
    );
  }
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden || !loadSettings().lockOnHide) return;
    idle?.stop();
    lockNow();
  });
}

/**
 * The stored node configuration replaces the build default: the desktop
 * shell's endpoint first, then any explicit choice from Settings. With
 * `VITE_DRYPT_TRANSPORT=wasm` (or the wasm transport in Settings) the node
 * runs in the page instead; if the bundle is missing the portal falls back to
 * HTTP rather than failing.
 */
async function boot(): Promise<void> {
  const preferences = loadSettings();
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
    if (preferences.nodeEndpoint) setEndpoint(preferences.nodeEndpoint);
    if (preferences.nodeToken) setAuthToken(preferences.nodeToken);
    if (preferences.transport === "wasm" || import.meta.env.VITE_DRYPT_TRANSPORT === "wasm") {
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
  // Every account is a wallet with a name: no shell renders without one.
  await mountIdentityGate();
  mountProfileChip(profileHost);
  mountNodeStatus(nodeHost);
  booted = true;
  render();
  if (needsOnboarding()) showTour();
  armAutoLock();
  window.dispatchEvent(new Event("drypt:booted"));
}

void boot().catch(bootFailure);
