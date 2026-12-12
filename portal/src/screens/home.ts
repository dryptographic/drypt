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
      "Your money, held by you",
      "drypt is private digital cash. Every payment is a sealed note only you can open, and the network settles it without learning who you are.",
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
          ? "Nothing here yet. Unlock your wallet to receive, mint or import money."
          : `${plural(notes.length, "sealed note")} held · amounts open in the Wallet, where your keys live.`,
      ),
      el("a", { class: "button ghost", href: "#/wallet" }, "See your money"),
    ),
    nodeSlot,
    el(
      "nav",
      { class: "home-actions", "aria-label": "Where to go next" },
      action("#/wallet", "Wallet", "Your money", "Hold, send and receive it - and claim an @handle so people can find you."),
      action("#/assets", "Create", "Make a coin", "Name it, choose who can mint it, and get a scannable mark."),
      action("#/market", "Market", "Find and trade coins", "Search every minted coin, see its market, swap or open one."),
      action("#/vault", "Stable", "Borrow DRIP", "Mint the dollar unit against collateral - a loan you can repay."),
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
        el("p", { class: "eyebrow" }, "Network"),
        el("p", { class: "hero-number" }, String(status.height)),
      ),
      el("span", { class: "chip ok" }, "online"),
    ),
    el(
      "dl",
      { class: "stats" },
      el("div", { class: "pair" }, el("dt", {}, "network"), el("dd", {}, status.protocol)),
      el("div", { class: "pair" }, el("dt", {}, "app version"), el("dd", {}, status.version)),
      el("div", { class: "pair" }, el("dt", {}, "blocks so far"), el("dd", {}, String(status.height))),
      el("div", { class: "pair" }, el("dt", {}, "sealed notes"), el("dd", {}, String(status.notes))),
    ),
    el("a", { class: "button ghost", href: "#/cloud" }, "Browse the chain"),
  );
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}
