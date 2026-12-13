/** Minimal DOM helpers shared by the screens. */

import { isDesktop } from "./desktop.ts";
import { define } from "./glossary.ts";

type Child = Node | string;

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string> = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) {
    if (name === "class") node.className = value;
    else node.setAttribute(name, value);
  }
  node.append(...children);
  return node;
}

export function screenHead(
  eyebrow: string,
  title: string,
  lede: string | HTMLElement,
  state?: StateKind,
): HTMLElement {
  return el(
    "header",
    { class: "head" },
    el("p", { class: "eyebrow" }, eyebrow),
    el("div", { class: "head-title" }, el("h1", {}, title), state ? stateBadge(state) : ""),
    typeof lede === "string" ? el("p", { class: "lede" }, lede) : lede,
  );
}

let noteCount = 0;

/**
 * A screen lede that opens: the one sentence stays, and the definitions come
 * from the glossary so the same word means the same thing on every screen.
 */
export function glossaryNote(summary: string, terms: string[]): HTMLElement {
  noteCount += 1;
  const id = `what-${noteCount}`;
  const panel = el("div", { class: "what-panel", id, hidden: "" });
  for (const term of terms) {
    const definition = define(term);
    if (definition) panel.append(el("p", {}, el("strong", {}, term), definition));
  }
  const toggle = el(
    "button",
    { class: "what-toggle", type: "button", "aria-expanded": "false", "aria-controls": id },
    "What is this?",
  );
  toggle.addEventListener("click", () => {
    const open = toggle.getAttribute("aria-expanded") === "true";
    toggle.setAttribute("aria-expanded", String(!open));
    toggle.textContent = open ? "What is this?" : "Close";
    panel.hidden = open;
  });
  return el("div", { class: "what" }, el("p", { class: "lede" }, summary, " ", toggle), panel);
}

export function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** What a screen's numbers actually come from. */
export type StateKind = "live" | "sandbox" | "readonly";

const STATE_LABELS: Record<StateKind, { label: string; title: string }> = {
  live: { label: "live", title: "Custody: these are your keys and your money." },
  sandbox: {
    label: "devnet sandbox",
    title: "Served by the node's demo state - not connected to your wallet's money.",
  },
  readonly: { label: "read-only", title: "Read from the chain; nothing here can spend." },
};

/** One badge language for every money surface: live, sandbox or read-only. */
export function stateBadge(kind: StateKind): HTMLElement {
  const { label, title } = STATE_LABELS[kind];
  return el("span", { class: `chip state-${kind}`, title }, label);
}

/**
 * Two-click confirmation for irreversible actions: the first click arms the
 * button for a few seconds, the second runs. Returns the disarm function so a
 * caller can reset the button when the action's inputs change.
 */
export function arm(
  button: HTMLButtonElement,
  action: () => void,
  confirmLabel = "confirm",
  guard?: () => boolean,
): () => void {
  const label = button.textContent ?? "";
  let armed = false;
  let timer = 0;
  function disarm(): void {
    armed = false;
    window.clearTimeout(timer);
    button.textContent = label;
    delete button.dataset.armed;
  }
  button.addEventListener("click", () => {
    if (!armed) {
      // Invalid inputs never arm: the guard reports its own error and the
      // button stays innocent.
      if (guard && !guard()) return;
      armed = true;
      button.textContent = confirmLabel;
      button.dataset.armed = "true";
      timer = window.setTimeout(disarm, 3_000);
      return;
    }
    disarm();
    action();
  });
  return disarm;
}

/** A small button that copies `value`, reporting briefly in place. */
export function copyControl(value: string, label = "Copy"): HTMLButtonElement {
  const button = el("button", { class: "copy", type: "button", "aria-label": label }, "copy");
  button.addEventListener("click", () => {
    navigator.clipboard
      .writeText(value)
      .then(() => {
        button.textContent = "copied";
        window.setTimeout(() => {
          button.textContent = "copy";
        }, 1_200);
      })
      .catch(() => {
        button.textContent = "n/a";
      });
  });
  return button;
}

export function spinner(label: string): HTMLElement {
  return el(
    "div",
    { class: "loading", role: "status" },
    el("span", { class: "pulse", "aria-hidden": "true" }),
    label,
  );
}

/**
 * The node an error dialed, when the transport tagged it. Read structurally so
 * this helper stays free of the transport module.
 */
function endpointOf(error: unknown): string | null {
  if (typeof error === "object" && error !== null && "endpoint" in error) {
    const value = (error as { endpoint: unknown }).endpoint;
    if (typeof value === "string" && value.length > 0) return value;
  }
  return null;
}

/**
 * The one line a pane shows when the node cannot be read: what happened,
 * which node it dialed, and the single action that can fix it. The advice
 * differs by shell - inside the desktop app the node is the shell's own
 * sidecar, so "run drypt serve" would send the user to the wrong place.
 */
export function nodeProblem(error: unknown): string {
  const detail = message(error);
  const endpoint = endpointOf(error);
  const where = endpoint ? ` Dialed ${endpoint}.` : "";
  // A contract mismatch is not an outage: an older node answers, but not
  // in this app's language. Say so instead of sending the user to a retry
  // that cannot help.
  const mismatch = /unknown variant|expected exactly the fields|answered 404|Malformed .* state/i.test(
    detail,
  );
  if (mismatch) {
    const fix = isDesktop()
      ? " Quit the old node process, then use the node chip's Retry - the app ships its own current node."
      : " Restart it with this build's `drypt serve`, then retry.";
    return `${detail}${where} This node does not speak this app's contract: it is probably an older drypt build.${fix}`;
  }
  const action = isDesktop()
    ? " Use the node chip in the header to retry, or open its log."
    : " Start it with `drypt serve`, then retry.";
  return `${detail}${where}${action}`;
}

export function problem(title: string, detail: string, retry?: () => void): HTMLElement {
  const box = el(
    "div",
    { class: "notice notice-error", role: "alert" },
    el("strong", {}, title),
    el("span", {}, detail),
  );
  if (retry) {
    const button = el("button", { class: "button ghost", type: "button" }, "Try again");
    button.addEventListener("click", retry);
    box.append(button);
  }
  return box;
}
