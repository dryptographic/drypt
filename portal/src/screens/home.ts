import { mountDroplet } from "../droplet";
import { loadNotes } from "../notes";
import { fetchStatus, type Status } from "../rpc";
import { el, nodeProblem, problem, screenHead, spinner } from "../ui";

/**
 * The first screen: what drypt is, whether the node answers, what this browser
 * holds, and the three places worth going next. Cloud stays reachable as
 * "Network" - a block explorer is a tool, not a front door.
 */
export function mountHome(root: HTMLElement): () => void {
  const nodeSlot = el("div", { class: "slot" });
  const notes = loadNotes();

  async function loadNode(): Promise<void> {
    nodeSlot.replaceChildren(spinner("Reading the node…"));
    try {
      nodeSlot.replaceChildren(nodeView(await fetchStatus()));
    } catch (error) {
      nodeSlot.replaceChildren(
        problem("Node unreachable", nodeProblem(error), () => void loadNode()),
      );
    }
  }

  const hero = el("section", { class: "card home-hero" });
  const stopDroplet = mountDroplet(hero);

  root.append(
    screenHead(
      "Home",
      "Post-quantum money, held by you",
      "drypt is a private monetary substrate: a note is cash sealed to your keys, and the node settles it without ever learning who owns it.",
    ),
    hero,
    el(
      "section",
      { class: "card home-balance" },
      el("p", { class: "eyebrow" }, "In this browser"),
      el(
        "p",
        { class: "hero-number" },
        notes.length === 0 ? "0" : String(notes.length),
      ),
      el(
        "p",
        { class: "card-note" },
        notes.length === 0
          ? "No notes held yet. Import a sealed note in the Wallet."
          : `${plural(notes.length, "sealed note")} held · amounts open in the Wallet, where your keys live.`,
      ),
      el("a", { class: "button ghost", href: "#/wallet" }, "Open Wallet"),
    ),
    nodeSlot,
    el(
      "nav",
      { class: "home-actions", "aria-label": "Where to go next" },
      action("#/wallet", "Wallet", "Hold and spend notes", "Unlock with your recovery phrase, import notes, and send."),
      action("#/assets", "Assets", "Issuers and registries", "Register an asset, mint it, and read the registry."),
      action("#/trade", "Trade", "Pools and swaps", "Add liquidity, swap, and quote against the exchange."),
    ),
    el(
      "section",
      { class: "card trust" },
      el("p", { class: "eyebrow" }, "Audit status"),
      el("h2", {}, "Unaudited devnet"),
      el(
        "p",
        { class: "card-note" },
        "The cryptography is documented and the build is reproducible, but no external auditor has reviewed it yet. Treat funds as test funds.",
      ),
      el(
        "p",
        { class: "card-note" },
        "External audit: not yet performed · the brief is in docs/audit-scope.md.",
      ),
    ),
  );

  void loadNode();
  return stopDroplet;
}

function action(href: string, eyebrow: string, title: string, note: string): HTMLElement {
  return el(
    "a",
    { class: "home-action", href },
    el("p", { class: "eyebrow" }, eyebrow),
    el("h2", {}, title),
    el("p", { class: "card-note" }, note),
  );
}

function nodeView(status: Status): HTMLElement {
  return el(
    "article",
    { class: "card home-node" },
    el(
      "header",
      { class: "status-head" },
      el(
        "div",
        {},
        el("p", { class: "eyebrow" }, "Node"),
        el("p", { class: "hero-number" }, String(status.height)),
      ),
      el("span", { class: "chip ok" }, "online"),
    ),
    el(
      "dl",
      { class: "stats" },
      el("div", { class: "pair" }, el("dt", {}, "protocol"), el("dd", {}, status.protocol)),
      el("div", { class: "pair" }, el("dt", {}, "version"), el("dd", {}, status.version)),
      el("div", { class: "pair" }, el("dt", {}, "notes"), el("dd", {}, String(status.notes))),
    ),
    el("a", { class: "button ghost", href: "#/cloud" }, "Open Network"),
  );
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}
