import "./styles.css";
import { desktopSettings } from "./desktop";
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
  if (screen) cleanup = screen.mount(screenRoot);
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
  const settings = await desktopSettings();
  if (settings) setEndpoint(settings.node_endpoint);
  if (import.meta.env.VITE_DRYPT_TRANSPORT === "wasm" && (await loadWasmNode())) {
    setTransport("wasm");
  }
  booted = true;
  render();
}

void boot();
