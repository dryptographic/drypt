import { mountDroplet } from "../droplet";
import { loadNotes } from "../notes";
import { loadSettings } from "../settings";
import { loadIdentity } from "../identity";
import { loadHistory } from "../history";
import { subscribeSession, walletSession, type WalletSession } from "../session";
import { fetchAssets } from "../rpc";
import { registryMap, recentActivity, type AssetInfo, type ActivityLine } from "../activity";
import { shortHex } from "../format";
import { el } from "../ui";

/**
 * The first screen: who this wallet is, what this browser holds, and what it
 * last did. The identity header is the account line every money app owes its
 * user; the activity ledger is read from custody, so Home says something true
 * even with the node off. Symbols resolve from the node when it answers and
 * degrade to bounded ids when it does not: the node chip already owns outage
 * reporting.
 */
export function mountHome(root: HTMLElement): () => void {
  const identity = loadIdentity();
  const notes = loadNotes();
  const entries = loadHistory();
  const masked = loadSettings().hideBalances;
  const registry = new Map<string, AssetInfo>();

  const sessionSlot = el("span", { class: "chip idle" });
  const activitySlot = el("div", { class: "activity-slot" });

  const hero = el("section", { class: "home-hero" });
  const stopDroplet = mountDroplet(hero);

  const head = el(
    "header",
    { class: "account" },
    el("p", { class: "eyebrow" }, "Account"),
    el(
      "div",
      { class: "account-line" },
      el("h1", { class: "account-name" }, identity ? `@${identity.handle}` : "Your wallet"),
      sessionSlot,
    ),
    identity
      ? el(
          "p",
          { class: "account-address" },
          el("span", { class: "account-key" }, "view"),
          shortHex(identity.address.view_pk, 8, 6),
          el("span", { class: "account-key" }, "spend"),
          shortHex(identity.address.spend_pk, 8, 6),
        )
      : el(
          "p",
          { class: "account-address" },
          "No named identity in this vault yet: the unlock gate will ask for one.",
        ),
    el("p", { class: "lede" }, "Your money, held by you. Every payment is a sealed note only you can open."),
  );

  const activity = el(
    "section",
    { class: "card activity-card" },
    el(
      "header",
      { class: "card-head" },
      el(
        "div",
        {},
        el("p", { class: "eyebrow" }, "Ledger"),
        el("h2", {}, "Recent activity"),
      ),
      el(
        "span",
        { class: "card-aside" },
        masked ? "•••" : String(notes.length),
        ` note${notes.length === 1 ? "" : "s"} in custody`,
      ),
    ),
    activitySlot,
    el("a", { class: "quiet-link", href: "#/wallet" }, "Open the wallet", el("span", { "aria-hidden": "true" }, " →")),
  );

  const index = el(
    "nav",
    { class: "index", "aria-label": "Where to go next" },
    indexRow("01", "#/wallet", "Wallet", "Hold, send and receive: claim an @handle so people can find you."),
    indexRow("02", "#/create", "Create", "Name a coin, choose who can mint it, publish a scannable mark."),
    indexRow("03", "#/market", "Market", "Search every minted coin and trade on the node's devnet pools.", "sandbox"),
    indexRow("04", "#/stable", "Stable", "The stability pool: deposit the dollar unit, earn the seized collateral.", "sandbox"),
  );

  const seal = el(
    "section",
    { class: "seal" },
    el("p", { class: "eyebrow" }, "Audit status"),
    el(
      "p",
      { class: "seal-line" },
      el("span", { class: "seal-lamp", "aria-hidden": "true" }),
      "Unaudited devnet",
    ),
    el(
      "p",
      { class: "card-note" },
      "The cryptography is documented and the build is reproducible, but no external auditor has reviewed it. Treat funds as test funds: the brief is in docs/audit-scope.md.",
    ),
  );

  root.append(head, hero, activity, index, seal);

  function renderSession(session: WalletSession | null): void {
    const [label, tone] =
      session === null
        ? ["locked", "idle"]
        : session.mode === "watch"
          ? ["watch only", "warn"]
          : ["session open", "ok"];
    sessionSlot.className = `chip ${tone}`;
    sessionSlot.textContent = label;
  }
  renderSession(walletSession());
  const unsubscribe = subscribeSession(renderSession);

  function renderActivity(): void {
    const lines = recentActivity(entries, 6, registry);
    if (lines.length === 0) {
      activitySlot.replaceChildren(
        el(
          "div",
          { class: "activity-empty" },
          el("p", {}, "Nothing has moved through this browser yet."),
          el("p", { class: "card-note" }, "Receive a note, send one, or mint a coin: each action lands here as a receipt."),
        ),
      );
      return;
    }
    activitySlot.replaceChildren(
      el(
        "ol",
        { class: "activity-list" },
        ...lines.map((line) => activityRow(line, masked)),
      ),
    );
  }
  renderActivity();

  // Symbols are a nicety: the ledger renders at once with bounded ids and is
  // upgraded only if this mount is still alive when the node answers.
  let live = true;
  fetchAssets()
    .then((assets) => {
      if (!live) return;
      for (const [id, info] of registryMap(assets)) registry.set(id, info);
      renderActivity();
    })
    .catch(() => {
      // Offline is not Home's error to report: the header chip owns it.
    });

  return () => {
    live = false;
    unsubscribe();
    stopDroplet();
  };
}

function activityRow(line: ActivityLine, masked: boolean): HTMLElement {
  const meta = [
    line.counterparty,
    line.when,
    line.height === null ? null : `block ${line.height}`,
  ].filter((part): part is string => part !== null);
  return el(
    "li",
    { class: "activity-row", "data-kind": line.kind },
    el("span", { class: "activity-lamp", "aria-hidden": "true" }),
    el(
      "span",
      { class: "activity-body" },
      el("span", { class: "activity-verb" }, line.verb),
      el("span", { class: "activity-meta" }, meta.join(" · ")),
    ),
    el(
      "span",
      { class: "activity-amount" },
      line.sign ? el("span", { class: "activity-sign" }, line.sign) : "",
      masked ? "•••" : line.amount,
      el("span", { class: "activity-unit" }, line.unit),
    ),
  );
}

function indexRow(
  number: string,
  href: string,
  title: string,
  note: string,
  state?: "sandbox",
): HTMLElement {
  return el(
    "a",
    { class: "index-row", href },
    el("span", { class: "index-number", "aria-hidden": "true" }, number),
    el(
      "span",
      { class: "index-body" },
      el(
        "span",
        { class: "index-title" },
        title,
        state ? el("span", { class: "chip state-sandbox" }, "devnet sandbox") : "",
      ),
      el("span", { class: "index-note" }, note),
    ),
    el("span", { class: "index-arrow", "aria-hidden": "true" }, "→"),
  );
}
