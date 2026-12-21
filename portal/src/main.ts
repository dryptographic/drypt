import "./styles.css";
import "./screens/learn.css";
import { desktopSettings, getSecret, isDesktop, nodeToken, setSecret } from "./desktop";
import { mountTitlebar } from "./titlebar";
import { setAuthToken, setEndpoint, setTransport } from "./rpc";
import { loadWasmNode } from "./wasm";
import { mountAssets } from "./screens/assets";
import { mountCloud } from "./screens/cloud";
import { mountLearn } from "./screens/learn";
import { mountHome } from "./screens/home";
import { mountSettings } from "./screens/settings";
import { mountTrade } from "./screens/trade";
import { mountCoin } from "./screens/coin";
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
import { paletteItems, pickPaletteItem, type PaletteAction } from "./commands";
import { loadSettings, subscribeSettings, takeLegacyNodeToken } from "./settings";
import { configureNode } from "./node-config";
import { loadIdentity } from "./identity";
import { readVaultRecord } from "./custody";
import { recoveryKit } from "./vault-key";
import { el } from "./ui";
import { createNavigation } from "./navigation";
import { createSwipeNav } from "./swipe-nav";
import { mountSwipeIndicator } from "./swipe-indicator";
import { watchWidth } from "./width";

type Screen = {
  id: string;
  label: string;
  group: string;
  mount: (root: HTMLElement) => () => void;
  /** Reachable by hash, but not listed in the rail or the palette. */
  hidden?: boolean;
};

const screens: Screen[] = [
  { id: "home", label: "Home", group: "Start", mount: mountHome },
  { id: "wallet", label: "Wallet", group: "Money", mount: mountWallet },
  { id: "create", label: "Create", group: "Money", mount: mountAssets },
  { id: "market", label: "Market", group: "Trade", mount: mountTrade },
  { id: "stable", label: "Stable", group: "Trade", mount: mountVault },
  { id: "network", label: "Network", group: "Network", mount: mountCloud },
  { id: "settings", label: "Settings", group: "System", mount: mountSettings },
  // The reference page lost its place as a launch landing; it belongs beside
  // Settings, where a user goes to learn how the thing works.
  { id: "learn", label: "Learn", group: "System", mount: mountLearn },
];

/** Old route ids stay working: links in notes, docs and bookmarks outlive a rename. */
const ALIASES: Record<string, string> = {
  assets: "create",
  trade: "market",
  vault: "stable",
  cloud: "network",
  welcome: "learn",
};

const app = document.querySelector<HTMLDivElement>("#app");
if (!app) throw new Error("#app is missing from index.html");
const root: HTMLDivElement = app;

// One width source for the shell's page-level bands; components below it use
// container queries against their own box instead of re-reading the window.
watchWidth((band) => {
  document.documentElement.dataset.viewport = band;
});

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
          el("span", {}, "Open the developer console for the full stack."),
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
  if (screen.hidden) continue;
  let group = railGroups.get(screen.group);
  if (!group) {
    group = el("div", { class: "rail-group" }, el("p", { class: "rail-label" }, screen.group));
    railGroups.set(screen.group, group);
    rail.append(group);
  }
  const link = el("a", { class: "rail-link", href: `#/${screen.id}` }, screen.label);
  railLinks.set(screen.id, link);
  group.append(link);
}

const screenRoot = el("main", { id: "screen", class: "screen", tabindex: "-1" });
const accountHost = el("div", { class: "account-host" });
const nodeHost = el("div", { class: "node-host" });
const helpHost = el("div", { class: "help-host" });
const lockButton = el(
  "button",
  { class: "help-summary lock-button", type: "button", "aria-label": "Lock the vault", title: "Lock" },
  "lock",
);
lockButton.addEventListener("click", lockNow);

// One short-lived sentence for palette actions (the command itself closes the
// palette, so its result needs somewhere to land).
const statusLine = el("p", { class: "shell-status", role: "status", "aria-live": "polite" });
let statusTimer = 0;
function announce(text: string): void {
  statusLine.textContent = text;
  window.clearTimeout(statusTimer);
  statusTimer = window.setTimeout(() => {
    if (statusLine.textContent === text) statusLine.textContent = "";
  }, 4_000);
}

/** The palette's actions: each returns a sentence to announce, or null. */
const paletteActions: PaletteAction[] = [
  {
    id: "action:lock",
    label: "Lock the vault",
    run: () => {
      lockNow();
      return null;
    },
  },
  {
    id: "action:copy-address",
    label: "Copy my address",
    run: async () => {
      const identity = loadIdentity();
      if (!identity) return "No address in this profile yet: claim a handle first.";
      try {
        await navigator.clipboard.writeText(JSON.stringify(identity.address));
        return "Address copied.";
      } catch {
        return "The clipboard is not available here.";
      }
    },
  },
  {
    id: "action:replay-tour",
    label: "Replay the tour",
    run: () => {
      showTour();
      return null;
    },
  },
  {
    id: "action:export-kit",
    label: "Download recovery kit",
    run: () => {
      const record = readVaultRecord();
      if (!record) return "No vault is stored in this browser.";
      const blob = new Blob([JSON.stringify(recoveryKit(record), null, 2)], {
        type: "application/json",
      });
      const url = URL.createObjectURL(blob);
      const link = el("a", {
        href: url,
        download: `drypt-recovery-${new Date().toISOString().slice(0, 10)}.json`,
      });
      link.click();
      URL.revokeObjectURL(url);
      return "Recovery kit downloaded.";
    },
  },
];

const palette = mountPalette(
  paletteItems(
    screens.filter((screen) => !screen.hidden),
    paletteActions,
  ),
  (item) => {
    void pickPaletteItem(item, {
      screens: screens.filter((screen) => !screen.hidden),
      actions: paletteActions,
      navigate: (hash) => {
        location.hash = hash;
      },
    }).then((announcement) => {
      if (announcement) announce(announcement);
    });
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
    accountHost,
    nodeHost,
    helpHost,
    lockButton,
  ),
  el("div", { class: "shell-body" }, rail, screenRoot),
  statusLine,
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

type Route = { id: string; coin?: string };

function active(): Route {
  // A hash may carry a query (`#/market?asset=<id>`), so route on its path.
  const id = location.hash.replace(/^#\/?/, "").split("?")[0];
  // The empty hash is the launch landing; an unknown route still falls to Home.
  if (!id) return { id: "home" };
  // One coin has its own page: `#/asset/<64 hex>`.
  const coin = /^asset\/([0-9a-f]{64})$/i.exec(id);
  if (coin) return { id: "coin", coin: coin[1].toLowerCase() };
  const canonical = ALIASES[id] ?? id;
  return { id: screens.some((screen) => screen.id === canonical) ? canonical : "home" };
}

/** Mounts one screen, painting a readable failure instead of a blank one. */
function mountScreen(mount: (root: HTMLElement) => () => void): void {
  try {
    cleanup = mount(screenRoot);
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

function render(): void {
  cleanup?.();
  cleanup = null;
  const route = active();
  for (const [screenId, link] of railLinks) {
    if (screenId === route.id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  screenRoot.replaceChildren();
  screenRoot.dataset.screen = route.id;
  const coin = route.coin;
  if (coin) {
    mountScreen((into) => mountCoin(into, coin));
    return;
  }
  const screen = screens.find((candidate) => candidate.id === route.id);
  if (screen) mountScreen(screen.mount);
}

const nav = createNavigation(location.hash || "#/home");

/** Renders a destination, then puts the viewport where it wants to be. */
function travel(result: { hash: string; scroll: number | null }): void {
  render();
  requestAnimationFrame(() => {
    const max = Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
    window.scrollTo({ top: result.scroll === null ? 0 : Math.min(result.scroll, max) });
  });
}

/** Moves through the in-memory stacks without adding a browser history entry. */
function move(direction: "back" | "forward"): boolean {
  const result = nav.go(direction, window.scrollY);
  if (!result) return false;
  history.replaceState(null, "", result.hash);
  travel(result);
  return true;
}

window.addEventListener("hashchange", () => {
  if (!booted) return;
  // A link click opens at the top; the browser's own back restores where you were.
  travel(nav.arrive(location.hash || "#/home", window.scrollY));
});

const swipe = createSwipeNav(
  {
    onSwipe: (direction) => {
      move(direction);
    },
    canSwipe: (direction) => booted && nav.can(direction),
  },
  window,
);
mountSwipeIndicator(document.body, swipe);

document.addEventListener("keydown", (event) => {
  if (!booted) return;
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    palette.open();
    return;
  }
  // The keyboard and the swipe are the same move: back is ⌘[ on macOS and
  // Alt+Left elsewhere, forward the mirror.
  const mac = /mac/i.test(navigator.userAgent);
  const back = mac
    ? event.metaKey && event.code === "BracketLeft"
    : event.altKey && event.code === "ArrowLeft";
  const forward = mac
    ? event.metaKey && event.code === "BracketRight"
    : event.altKey && event.code === "ArrowRight";
  if (!back && !forward) return;
  // A field keeps its own editing keys.
  const target = event.target;
  if (
    target instanceof HTMLElement &&
    (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName))
  ) {
    return;
  }
  if (move(back ? "back" : "forward")) event.preventDefault();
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
  try {
    // The per-launch sidecar token and the shell's resolved endpoint win over
    // anything stored: see node-config.ts.
    await configureNode(
      {
        launchToken: nodeToken,
        shellSettings: desktopSettings,
        isDesktop,
        storedToken: () => getSecret("node.token"),
        storeToken: (token) => setSecret("node.token", token),
        legacyToken: takeLegacyNodeToken,
        setAuthToken,
        setEndpoint,
      },
      preferences,
    );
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
  mountProfileChip(accountHost);
  mountNodeStatus(nodeHost);
  booted = true;
  render();
  if (needsOnboarding()) showTour();
  armAutoLock();
  window.dispatchEvent(new Event("drypt:booted"));
}

void boot().catch(bootFailure);
