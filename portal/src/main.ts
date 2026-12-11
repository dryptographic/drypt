import "./styles.css";
import { desktopSettings } from "./desktop";
import { mountTitlebar } from "./titlebar";
import { setEndpoint, setTransport } from "./rpc";
import { loadWasmNode } from "./wasm";
import { mountAssets } from "./screens/assets";
import { mountCloud } from "./screens/cloud";
import { mountTrade } from "./screens/trade";
import { mountVault } from "./screens/vault";
import { mountWallet } from "./screens/wallet";
import { el } from "./ui";

type Screen = {
  id: string;
  label: string;
  mount: (root: HTMLElement) => () => void;
};

const screens: Screen[] = [
  { id: "wallet", label: "Wallet", mount: mountWallet },
  { id: "assets", label: "Assets", mount: mountAssets },
  { id: "vault", label: "Vault", mount: mountVault },
  { id: "trade", label: "Trade", mount: mountTrade },
  { id: "cloud", label: "Cloud", mount: mountCloud },
];

const app = document.querySelector<HTMLDivElement>("#app");
if (!app) throw new Error("#app is missing from index.html");
const root: HTMLDivElement = app;
// Drop the static boot fallback from index.html; from here the app renders.
root.replaceChildren();
mountTitlebar();

const tabs = el("nav", { class: "tabs", "aria-label": "Screens" });
const tabLinks = new Map<string, HTMLAnchorElement>();
for (const screen of screens) {
  const link = el("a", { class: "tab", href: `#/${screen.id}` }, screen.label);
  tabLinks.set(screen.id, link);
  tabs.append(link);
}

const screenRoot = el("main", { id: "screen", class: "screen" });

app.append(
  el(
    "div",
    { class: "shell" },
    el(
      "header",
      { class: "bar" },
      el(
        "a",
        { class: "brand", href: "#/cloud" },
        el("span", { class: "mark", "aria-hidden": "true" }),
        "drypt",
      ),
      tabs,
      el("span", { class: "badge" }, "drypt/0"),
    ),
    screenRoot,
    el("footer", { class: "foot" }, "post-quantum monetary substrate · local node"),
  ),
);

let cleanup: (() => void) | null = null;

function active(): string {
  const id = location.hash.replace(/^#\/?/, "");
  return screens.some((screen) => screen.id === id) ? id : "cloud";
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
        el("span", { class: "brand" }, el("span", { class: "mark", "aria-hidden": "true" }), "drypt"),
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

let booted = false;

window.addEventListener("hashchange", () => {
  if (booted) render();
});

/**
 * In the desktop shell the stored node endpoint replaces the build default.
 * With `VITE_DRYPT_TRANSPORT=wasm` the node runs in the page instead; if the
 * wasm bundle is missing the portal falls back to HTTP rather than failing.
 */
async function boot(): Promise<void> {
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
  booted = true;
  render();
  window.dispatchEvent(new Event("drypt:booted"));
}

window.addEventListener("error", (event) => {
  if (!booted) bootFailure(event.error ?? event.message);
});
window.addEventListener("unhandledrejection", (event) => {
  if (!booted) bootFailure(event.reason);
});

void boot().catch(bootFailure);
