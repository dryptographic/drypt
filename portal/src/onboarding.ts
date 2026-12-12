/**
 * The first-run tour: what drypt is, what a note is, how assets work, how
 * custody works, and where to go next.
 *
 * It is a modal dialog with a focus trap and arrow-key navigation, skippable
 * with Esc, remembered in `drypt.onboarded.v1`, and replayable from Help.
 */

import { mountDroplet } from "./droplet.ts";
import { dropletMark } from "./mark.ts";
import { el } from "./ui.ts";

export const ONBOARDED_KEY = "drypt.onboarded.v1";

/** The slice of storage onboarding needs; tests pass a Map-backed double. */
export type OnboardingStorage = Pick<Storage, "getItem" | "setItem">;

export type OnboardingStep = {
  id: "what" | "notes" | "assets" | "safety" | "path";
  eyebrow: string;
  title: string;
  lede: string;
  points: string[];
};

export const STEPS: OnboardingStep[] = [
  {
    id: "what",
    eyebrow: "01 · what drypt is",
    title: "Post-quantum money, held by you",
    lede: "drypt is a monetary substrate: hash-based commitments for the ledger, ML-KEM and ML-DSA for sealing and signatures. The node settles transactions without learning who owns what.",
    points: [
      "Notes are cash, sealed to your keys and committed on chain.",
      "The ledger keeps commitments and nullifiers - never owners.",
      "Everything runs locally: no telemetry, no cloud.",
    ],
  },
  {
    id: "notes",
    eyebrow: "02 · notes",
    title: "A note is the money",
    lede: "A note is a ciphertext addressed to your view and spend keys. The chain stores its commitment; spending publishes its nullifier. Nothing links the two.",
    points: [
      "The sealed ciphertext is the funds: lose it and the money is gone.",
      "The wallet opens notes in the page; keys never reach the node.",
      "Importing a note is taking custody of it.",
    ],
  },
  {
    id: "assets",
    eyebrow: "03 · assets",
    title: "Assets are minted, not listed",
    lede: "An asset is a registry entry with a 32-byte id anyone can recompute. An issuer key signs every mint, and the node only sees the issuer's commitment.",
    points: [
      "The native unit is the first registry entry.",
      "An issuerless asset mints from the devnet faucet instead.",
      "Issuer seeds live in this browser: back them up.",
    ],
  },
  {
    id: "safety",
    eyebrow: "04 · safety",
    title: "Your keys, your custody",
    lede: "The recovery phrase derives your keys inside the page. No server - including the node - ever sees it.",
    points: [
      "Back up the phrase and every issuer seed, offline.",
      "This is an unaudited devnet: treat funds as test funds.",
      "Lock the wallet when you walk away; a hidden window locks too.",
    ],
  },
  {
    id: "path",
    eyebrow: "05 · where to start",
    title: "Choose a path",
    lede: "You can change your mind at any time - Help replays this tour.",
    points: [],
  },
];

/** The last step's exits; each is a screen id. */
export const PATHS = [
  { id: "wallet", label: "Hold and spend notes", hint: "Open the Wallet" },
  { id: "assets", label: "Issue an asset", hint: "Open Assets" },
  { id: "home", label: "Look around first", hint: "Stay on Home" },
] as const;

function read(storage: OnboardingStorage): string | null {
  try {
    return storage.getItem(ONBOARDED_KEY);
  } catch {
    return null;
  }
}

/** Whether the tour should open: only when it has never been completed. */
export function needsOnboarding(storage: OnboardingStorage = localStorage): boolean {
  return read(storage) === null;
}

/**
 * Records completion. A full or blocked storage is not fatal: the tour simply
 * replays next launch, which beats refusing to close it.
 */
export function completeOnboarding(storage: OnboardingStorage = localStorage): void {
  try {
    storage.setItem(ONBOARDED_KEY, JSON.stringify({ version: 1, completedAt: new Date().toISOString() }));
  } catch {
    // Nothing to do: the tour is replayable and never blocks the app.
  }
}

export type OnboardingOptions = {
  /** Ends the tour; `destination` is a screen id, or null to stay put. */
  onClose: (destination: string | null) => void;
  storage?: OnboardingStorage;
  startAt?: number;
};

export function mountOnboarding(options: OnboardingOptions): HTMLElement {
  const storage = options.storage ?? localStorage;
  let index = Math.min(Math.max(options.startAt ?? 0, 0), STEPS.length - 1);

  const progress = el("p", { class: "eyebrow" });
  const art = el("div", { class: "onboarding-art", "aria-hidden": "true" });
  const title = el("h1", { id: "onboarding-title", tabindex: "-1" });
  const lede = el("p", { class: "lede" });
  const points = el("ul", { class: "onboarding-points" });
  const paths = el("div", { class: "onboarding-paths" });
  const dots = el("div", { class: "onboarding-dots", "aria-hidden": "true" });
  const back = el("button", { class: "button ghost", type: "button" }, "Back");
  const next = el("button", { class: "button", type: "button" }, "Continue");
  const skip = el("button", { class: "onboarding-skip", type: "button" }, "Skip");

  const dialog = el(
    "div",
    {
      class: "onboarding",
      role: "dialog",
      "aria-modal": "true",
      "aria-labelledby": "onboarding-title",
      tabindex: "-1",
    },
    el(
      "div",
      { class: "onboarding-panel" },
      el("header", { class: "onboarding-head" }, progress, skip),
      el(
        "div",
        { class: "onboarding-body" },
        art,
        el("div", { class: "onboarding-copy" }, title, lede, points, paths),
      ),
      el("footer", { class: "onboarding-foot" }, dots, el("div", { class: "actions" }, back, next)),
    ),
  );

  function finish(destination: string | null): void {
    completeOnboarding(storage);
    options.onClose(destination);
  }

  function go(delta: number): void {
    index = Math.min(Math.max(index + delta, 0), STEPS.length - 1);
    render();
  }

  function render(): void {
    const step = STEPS[index];
    progress.textContent = `Step ${index + 1} of ${STEPS.length}`;
    art.replaceChildren();
    if (index === 0) mountDroplet(art, { expandable: false });
    else art.append(dropletMark(48));
    title.textContent = step.title;
    lede.textContent = step.lede;
    points.replaceChildren(...step.points.map((point) => el("li", {}, point)));
    back.disabled = index === 0;
    next.textContent = index === STEPS.length - 1 ? "Finish" : "Continue";
    dots.replaceChildren(
      ...STEPS.map((_, dot) =>
        el("span", { class: dot === index ? "dot dot-active" : "dot" }),
      ),
    );
    paths.replaceChildren();
    const last = step.id === "path";
    next.hidden = last;
    paths.hidden = !last;
    if (last) {
      for (const path of PATHS) {
        const button = el(
          "button",
          { class: "onboarding-path", type: "button" },
          el("strong", {}, path.label),
          el("span", {}, path.hint),
        );
        button.addEventListener("click", () => finish(path.id));
        paths.append(button);
      }
    }
    if (dialog.isConnected) title.focus();
  }

  function trap(event: KeyboardEvent): void {
    const focusable = [
      ...dialog.querySelectorAll<HTMLElement>(
        "button, [href], input, select, textarea, [tabindex]:not([tabindex='-1'])",
      ),
    ].filter((node) => !node.hasAttribute("disabled") && !node.hidden);
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    const current = document.activeElement;
    if (event.shiftKey && (current === first || current === dialog)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && current === last) {
      event.preventDefault();
      first.focus();
    }
  }

  dialog.addEventListener("keydown", (event) => {
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      event.preventDefault();
      go(1);
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      event.preventDefault();
      go(-1);
    } else if (event.key === "Escape") {
      event.preventDefault();
      finish(null);
    } else if (event.key === "Tab") {
      trap(event);
    }
  });

  back.addEventListener("click", () => go(-1));
  next.addEventListener("click", () => {
    if (index === STEPS.length - 1) finish(null);
    else go(1);
  });
  skip.addEventListener("click", () => finish(null));

  render();
  // The dialog is appended by the caller right after this returns; focus once
  // it is actually in the document.
  queueMicrotask(() => title.focus());
  return dialog;
}
