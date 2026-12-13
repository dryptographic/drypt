import { mountDroplet } from "../droplet";
import { loadNotes } from "../notes";
import { loadSettings } from "../settings";
import { el, screenHead, stateBadge } from "../ui";
import type { StateKind } from "../ui";

/**
 * The first screen: what drypt is, what this browser holds, and the places
 * worth going next. The node's own vitals live in the header chip, so Home
 * does not repeat them; tools that run on the node's devnet sandbox say so
 * right where they are offered.
 */
export function mountHome(root: HTMLElement): () => void {
  const notes = loadNotes();
  const masked = loadSettings().hideBalances;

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
        masked ? "•••" : String(notes.length),
        el("span", { class: "hero-unit" }, notes.length === 1 ? "note" : "notes"),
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
    el(
      "nav",
      { class: "home-actions", "aria-label": "Where to go next" },
      action("#/wallet", "Wallet", "Your money", "Hold, send and receive it - and claim an @handle so people can find you."),
      action("#/create", "Create", "Make a coin", "Name it, choose who can mint it, and get a scannable mark."),
      action(
        "#/market",
        "Market",
        "Find and trade coins",
        "Search every minted coin and inspect its market. Swaps run on the node's devnet pool state, not on the money in your wallet.",
        "sandbox",
      ),
      action(
        "#/stable",
        "Stable",
        "Mint the dollar unit",
        "Borrow DRIP against collateral - a loan you can repay. This runs on the node's devnet sandbox, not your wallet.",
        "sandbox",
      ),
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

  return stopDroplet;
}

function action(
  href: string,
  eyebrow: string,
  title: string,
  note: string,
  state?: StateKind,
): HTMLElement {
  return el(
    "a",
    { class: "home-action", href },
    el("p", { class: "eyebrow" }, eyebrow),
    el("div", { class: "action-title" }, el("h2", {}, title), state ? stateBadge(state) : ""),
    el("p", { class: "card-note" }, note),
  );
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}
