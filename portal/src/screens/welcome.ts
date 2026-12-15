/**
 * The launch landing: drypt as the water cycle it already is, a spring of
 * keys, a stream of notes, a well of a node, rain when a coin is minted, an
 * estuary of pools, and the tide of the stable unit.
 *
 * The piece is an infographic, not a brochure: every stop links to the real
 * screen that does the thing, and the two field questions (a node on an
 * always-on laptop, moving custody to another machine) are answered in place
 * from `docs/run-a-node.md` and the custody model.
 *
 * Motion is CSS only. This module builds the DOM and arms the reveal
 * observer; `prefers-reduced-motion` removes every animation and leaves the
 * page whole.
 */

import { dropletMark } from "../mark.ts";
import { el } from "../ui.ts";

type Stage = {
  index: string;
  phase: string;
  title: string;
  body: string;
  route: string;
};

/** The cycle in the order money moves: phrase, note, ledger, mint, market, stable. */
const STAGES: Stage[] = [
  {
    index: "01",
    phase: "spring",
    title: "your keys",
    body: "a recovery phrase is the spring. view and spend keys are derived in the page; the node never sees them.",
    route: "wallet",
  },
  {
    index: "02",
    phase: "stream",
    title: "notes",
    body: "money moves as sealed notes. the ledger keeps a commitment; spending publishes a nullifier, never an owner.",
    route: "wallet",
  },
  {
    index: "03",
    phase: "basin",
    title: "the ledger",
    body: "a node is a well. it stores commitments and nullifiers, and cannot open a note or name who owns it.",
    route: "network",
  },
  {
    index: "04",
    phase: "rain",
    title: "a coin",
    body: "an issuer registers a name, symbol and decimals, then signs each mint. the number is minted, never supply.",
    route: "create",
  },
  {
    index: "05",
    phase: "estuary",
    title: "market",
    body: "coins meet in ownerless pools. a price is an observation on a waterline: a dryp mark, not a candle.",
    route: "market",
  },
  {
    index: "06",
    phase: "tide",
    title: "stable",
    body: "the stable unit is the tide you can read: a unit that aims to hold while the water moves. the vault is its shore.",
    route: "stable",
  },
];

type Sip = { index: string; title: string; body: string; route: string; action: string };

/** Five real stops from an empty coin to a minted one. */
const SIPS: Sip[] = [
  {
    index: "01",
    title: "open the wallet",
    body: "the vault is already unlocked for this session. notes, addresses and history live here, and the passphrase never leaves the device.",
    route: "wallet",
    action: "open wallet",
  },
  {
    index: "02",
    title: "name the coin",
    body: "on create, set a name, a symbol and decimals. the asset id is a hash of that descriptor: anyone can recompute it.",
    route: "create",
    action: "open create",
  },
  {
    index: "03",
    title: "seal the note",
    body: "a mint must back a note in the same block, so an authorisation cannot be separated from the money it creates.",
    route: "create",
    action: "open create",
  },
  {
    index: "04",
    title: "sign, then publish",
    body: "the issuer key signs the mint record in the page; the node checks it when the block applies. keep the issuer seed safe; it never reaches the node.",
    route: "create",
    action: "open create",
  },
  {
    index: "05",
    title: "read the waterline",
    body: "market draws minted totals and pool prices as dryp marks. minted is what issuance authorised, never claimed as supply.",
    route: "market",
    action: "open market",
  },
];

function prefersReducedMotion(): boolean {
  return (
    typeof matchMedia === "function" &&
    matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function sectionHead(eyebrow: string, titleId: string, title: string, lede: string): HTMLElement {
  return el(
    "header",
    { class: "wl-section-head" },
    el("p", { class: "eyebrow" }, eyebrow),
    el("h2", { id: titleId }, title),
    el("p", { class: "wl-lede" }, lede),
  );
}

function codeBlock(lines: string[]): HTMLElement {
  return el("pre", { class: "wl-code" }, el("code", {}, lines.join("\n")));
}

/** The calm caustic mark: three rings, the droplet, and water rising. */
function scene(): HTMLElement {
  const drops = [
    { x: "24%", delay: "0s", duration: "8.4s" },
    { x: "38%", delay: "-2.6s", duration: "7.2s" },
    { x: "52%", delay: "-5.1s", duration: "9.1s" },
    { x: "66%", delay: "-1.4s", duration: "7.8s" },
    { x: "78%", delay: "-4.2s", duration: "8.8s" },
    { x: "46%", delay: "-6.3s", duration: "10.2s" },
  ];
  return el(
    "div",
    { class: "wl-scene", "aria-hidden": "true" },
    el("div", { class: "wl-ring wl-ring-1" }),
    el("div", { class: "wl-ring wl-ring-2" }),
    el("div", { class: "wl-ring wl-ring-3" }),
    el("div", { class: "wl-core" }, dropletMark(96)),
    ...drops.map((drop) => {
      const bead = el("span", { class: "wl-drop" });
      bead.style.setProperty("--x", drop.x);
      bead.style.setProperty("--delay", drop.delay);
      bead.style.setProperty("--dur", drop.duration);
      return bead;
    }),
  );
}

function hero(jump: HTMLButtonElement): HTMLElement {
  return el(
    "header",
    { class: "wl-hero" },
    el(
      "div",
      { class: "wl-hero-copy" },
      el("p", { class: "eyebrow" }, "drypt · the water cycle of money"),
      el(
        "h1",
        { class: "wl-title" },
        "money flows like water. ",
        el("span", { class: "wl-bright" }, "you hold the spring."),
      ),
      el(
        "p",
        { class: "lede" },
        "drypt is a post-quantum monetary substrate: sealed notes on an append-only ledger, a native unit, coins anyone can issue, and pools that never need an owner. this is the whole cycle, from your phrase to your first mint, and the well that keeps it flowing.",
      ),
      el(
        "div",
        { class: "wl-actions" },
        el("a", { class: "button", href: "#/create" }, "make your first coin"),
        el("a", { class: "button ghost", href: "#/wallet" }, "open the wallet"),
        jump,
      ),
    ),
    scene(),
  );
}

function cycle(): HTMLElement {
  return el(
    "section",
    { class: "wl-section", "aria-labelledby": "wl-cycle-title" },
    sectionHead(
      "the cycle",
      "wl-cycle-title",
      "six stops from a phrase to a market",
      "each stop is a real screen. the metaphor borrows nothing the product does not already keep: notes, nullifiers, issuers and observations.",
    ),
    el(
      "ol",
      { class: "wl-cycle" },
      ...STAGES.map((stage) =>
        el(
          "li",
          { class: "wl-stop wl-reveal" },
          el(
            "a",
            { class: "wl-stop-link", href: `#/${stage.route}` },
            el("span", { class: "wl-stop-mark", "aria-hidden": "true" }, dropletMark(18)),
            el("span", { class: "wl-stop-index" }, stage.index),
            el("strong", { class: "wl-stop-title" }, stage.title),
            el("span", { class: "wl-stop-phase" }, stage.phase),
            el("span", { class: "wl-stop-body" }, stage.body),
            el("span", { class: "wl-stop-go" }, "open"),
          ),
        ),
      ),
    ),
  );
}

/**
 * The payout pool: what a swap fee is, where it goes, and what a stake can
 * expect. The constants are the code's (drypt-staking, drypt-amm), not a
 * brochure's, and the books identity is the one the reward ledger's tests
 * audit after every step.
 */
function staking(): HTMLElement {
  const stat = (value: string, label: string, note: string): HTMLElement =>
    el(
      "div",
      { class: "wl-stat wl-reveal" },
      el("span", { class: "wl-stat-value" }, value),
      el("span", { class: "wl-stat-label" }, label),
      el("p", { class: "wl-stat-note" }, note),
    );
  const step = (index: string, title: string, body: string): HTMLElement =>
    el(
      "li",
      { class: "wl-flow-step wl-reveal" },
      el("span", { class: "wl-flow-index", "aria-hidden": "true" }, index),
      el("div", { class: "wl-flow-copy" }, el("strong", {}, title), el("p", {}, body)),
    );
  return el(
    "section",
    { class: "wl-section wl-staking", "aria-labelledby": "wl-staking-title" },
    sectionHead(
      "the payout pool",
      "wl-staking-title",
      "staking: the fee comes back to whoever freezes",
      "a swap pays 0.3%. part of it deepens the pool; the rest is credited to the reward account of the asset you paid in and divided by stake. no treasury, no emission, no company in the path.",
    ),
    el(
      "div",
      { class: "wl-staking-stats" },
      stat("30 bps", "the swap fee", "the only rake. slippage is the trader's bound, never revenue."),
      stat("25 + 5", "bps, LP pools", "25 stay in the reserve for liquidity; 5 leave it for stakers of the input asset."),
      stat("32", "blocks to earn", "a young stake cannot dilute a fee that already landed."),
      stat("720", "blocks to thaw", "the principal unlocks; the stake keeps earning while it waits."),
    ),
    el(
      "div",
      { class: "wl-staking-flow" },
      el("p", { class: "eyebrow" }, "where a fee goes"),
      el(
        "ol",
        { class: "wl-flow" },
        step(
          "01",
          "a swap pays the fee",
          "charged in the input asset, out of the amount in. a minted pool has no LPs, so all 30 bps are routed to stakers.",
        ),
        step(
          "02",
          "one reward account per asset",
          "total staked, a monotone WAD index and the rounding remainder. the index only ever rises.",
        ),
        step(
          "03",
          "a stake freezes a note",
          "the amount and the index are public, the owner is not. the note's nullifier is recorded, so one note freezes once.",
        ),
        step(
          "04",
          "a claim pays the difference",
          "floor(amount × index / WAD) minus the settled baseline. rounding always favors the pool, never the claimer.",
        ),
      ),
    ),
    el(
      "div",
      { class: "wl-staking-books" },
      el("p", { class: "eyebrow" }, "the books, auditable"),
      codeBlock([
        "deposited = claimed + parked + remainder + dust / WAD",
        "          + Σ (pending + exact entitlement)",
      ]),
      el(
        "p",
        { class: "wl-note" },
        "a fee that arrives while nobody is staked is parked, and the first staker takes it. the sum of claims can never exceed the deposits: every unit is in exactly one place. a mint pays no fee: issuance is not a trade, so nothing enters the pool from it.",
      ),
    ),
    el(
      "div",
      { class: "wl-actions" },
      el("a", { class: "button", href: "#/market" }, "stake in the market"),
      el("a", { class: "button ghost", href: "#/stable" }, "earn in the stability pool"),
    ),
  );
}

function mint(): HTMLElement {
  return el(
    "section",
    { class: "wl-section", "aria-labelledby": "wl-mint-title" },
    sectionHead(
      "first sip",
      "wl-mint-title",
      "mint a coin before the kettle cools",
      "five steps, one screen each. the vault and identity gates have already done the hard part.",
    ),
    el(
      "ol",
      { class: "wl-mint" },
      ...SIPS.map((sip) =>
        el(
          "li",
          { class: "wl-sip wl-reveal" },
          el("span", { class: "wl-sip-index", "aria-hidden": "true" }, sip.index),
          el(
            "div",
            { class: "wl-sip-body" },
            el("strong", { class: "wl-sip-title" }, sip.title),
            el("p", {}, sip.body),
          ),
          el("a", { class: "wl-sip-go", href: `#/${sip.route}` }, sip.action),
        ),
      ),
    ),
  );
}

/** The laptop node: the runbook's steps, compressed to what a first well needs. */
function nodeCard(): HTMLElement {
  return el(
    "article",
    { class: "wl-card wl-reveal", id: "wl-node" },
    el("p", { class: "eyebrow" }, "the well"),
    el("h2", {}, "run your first node on an always-on laptop"),
    el(
      "p",
      { class: "wl-card-lede" },
      "an old laptop is a legitimate kickoff node: no gpu, no database, no account. a follower can run anywhere with an outbound connection; a seed needs a public port; a producer is a validator and keeps its seed secret.",
    ),
    el(
      "ol",
      { class: "wl-list" },
      el(
        "li",
        {},
        el("strong", {}, "build it."),
        codeBlock([
          "cargo build --release -p drypt-cli",
          "install -m 0755 target/release/drypt /usr/local/bin/drypt",
        ]),
      ),
      el(
        "li",
        {},
        el("strong", {}, "keep the lid open."),
        " disable sleep, stay wired, and leave disk headroom for blocks.log. a seed needs a stable public 8788/tcp; behind cgnat, run a follower instead: it can still dial out and sync.",
      ),
      el(
        "li",
        {},
        el("strong", {}, "serve it."),
        codeBlock([
          "drypt serve 127.0.0.1:8787 \\",
          "  --data-dir /var/lib/drypt \\",
          "  --chain-id testnet \\",
          "  --p2p 0.0.0.0:8788 \\",
          "  --seed seed1.drypt.network:8788 \\",
          "  --seed seed2.drypt.network:8788",
        ]),
      ),
      el(
        "li",
        {},
        el("strong", {}, "watch it."),
        codeBlock([
          "curl -s 127.0.0.1:8787/health",
          `curl -s 127.0.0.1:8787/rpc -d '{"method":"status"}'`,
        ]),
        " a height that never moves means no peers, no producer turn, or a stalled validator set: the chain has no finality yet.",
      ),
      el(
        "li",
        {},
        el("strong", {}, "back it up."),
        " the data directory is the chain: copy blocks.log and sandbox.jsonl. every block is re-validated on open, so a torn tail is dropped and a corrupt middle is reported, never skipped.",
      ),
    ),
    el(
      "details",
      { class: "wl-fold" },
      el("summary", {}, "what it costs, and what it does not earn"),
      el(
        "p",
        {},
        "no treasury owes a node a vps: drypt has no token sale and no company above it. run it because you want the network to exist; this fixed-set devnet has no staking reward. for anything long-lived, use the systemd unit in deploy/testnet: an unprivileged user, ",
        el("code", {}, "ProtectSystem=strict"),
        ", and a private tmp.",
      ),
    ),
  );
}

/** Custody on the move: the phrase restores keys; the sealed notes are the funds. */
function moveCard(): HTMLElement {
  return el(
    "article",
    { class: "wl-card wl-reveal" },
    el("p", { class: "eyebrow" }, "the spring travels"),
    el("h2", {}, "move to another machine without losing the water"),
    el(
      "p",
      { class: "wl-card-lede" },
      "the wallet is not the laptop. keys come from the phrase, and the sealed notes are the funds: carry those, not the machine.",
    ),
    el(
      "ol",
      { class: "wl-list" },
      el(
        "li",
        {},
        el("strong", {}, "on the old machine:"),
        " export the recovery kit from Settings first, then lock the vault. also write the recovery phrase and every issuer seed down offline; never in a chat, a cloud note or a screenshot.",
      ),
      el(
        "li",
        {},
        el("strong", {}, "take custody with you:"),
        " the kit is the portable copy of the vault: sealed notes and issuer keys, encrypted by your passphrase. a note is the money: if its ciphertext is lost the funds are gone, and the kit is useless without the passphrase.",
      ),
      el(
        "li",
        {},
        el("strong", {}, "on the new machine:"),
        " install drypt. at the vault gate, choose the recovery kit and unlock it with your passphrase. your identity phrase is what derives the same view and spend keys in the page; no server is involved.",
      ),
      el(
        "li",
        {},
        el("strong", {}, "import, then verify:"),
        " check the address and the balance before spending. the node only ever saw commitments and nullifiers; it cannot reconstruct your wallet for you.",
      ),
      el(
        "li",
        {},
        el("strong", {}, "retire the old one:"),
        " wipe it only after the new machine holds and spends. never spend one note from both: the first spend's nullifier burns it.",
      ),
    ),
    el(
      "p",
      { class: "wl-note" },
      "the desktop shell keeps its secrets in the os keychain, so they do not travel with the app. the phrase and the sealed notes do.",
    ),
  );
}

function close(): HTMLElement {
  return el(
    "section",
    { class: "wl-close wl-reveal", "aria-labelledby": "wl-close-title" },
    el("div", { class: "wl-close-mark", "aria-hidden": "true" }, dropletMark(44)),
    el("h2", { id: "wl-close-title" }, "the spring is open"),
    el(
      "p",
      {},
      "start with a wallet, mint a coin, leave a well running. help replays the tour whenever you want it.",
    ),
    el(
      "div",
      { class: "wl-actions" },
      el("a", { class: "button", href: "#/create" }, "make your first coin"),
      el("a", { class: "button ghost", href: "#/network" }, "see the network"),
    ),
  );
}

/**
 * Reveals each block once as it enters. Without IntersectionObserver (or with
 * reduced motion) everything is simply visible at once.
 */
function observeReveals(host: HTMLElement): () => void {
  const targets = [...host.querySelectorAll<HTMLElement>(".wl-reveal")];
  if (targets.length === 0) return () => undefined;
  if (prefersReducedMotion() || typeof IntersectionObserver !== "function") {
    for (const target of targets) target.dataset.seen = "true";
    return () => undefined;
  }
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        (entry.target as HTMLElement).dataset.seen = "true";
        observer.unobserve(entry.target);
      }
    },
    { rootMargin: "0px 0px -12% 0px", threshold: 0.15 },
  );
  for (const target of targets) observer.observe(target);
  return () => observer.disconnect();
}

export function mountWelcome(root: HTMLElement): () => void {
  const node = nodeCard();
  const jump = el("button", { class: "wl-link", type: "button" }, "run a node");
  jump.addEventListener("click", () => {
    node.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "start" });
  });

  const screen = el(
    "section",
    { class: "wl" },
    hero(jump),
    cycle(),
    staking(),
    mint(),
    el("div", { class: "wl-notes" }, node, moveCard()),
    close(),
  );
  root.append(screen);
  return observeReveals(screen);
}
