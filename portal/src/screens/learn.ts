/**
 * The Learn page: the whole reference, in one scroll.
 *
 * The cycle as the water it already is, the molecular primer that names each
 * part, the three pools side by side, the payout math, a first sip, the node
 * and custody field guides, and the glossary every screen draws from.
 *
 * Every stop links to the real screen that does the thing, and the index
 * scrolls in place. Motion is CSS only: this module builds the DOM and arms
 * the reveal observer; `prefers-reduced-motion` removes every animation and
 * leaves the page whole.
 */

import { mountCaustic } from "../caustic.ts";
import { mountDroplet } from "../droplet.ts";
import { GLOSSARY } from "../glossary.ts";
import { dropletMark } from "../mark.ts";
import { MOLECULES, type Molecule } from "../molecules.ts";
import { moleculeGlyph } from "../molecule-art.ts";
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

function hero(jump: HTMLButtonElement): HTMLElement {
  return el(
    "header",
    { class: "wl-hero" },
    el(
      "div",
      { class: "wl-hero-copy" },
      el("p", { class: "eyebrow" }, "drypt · the molecular money"),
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
    el("div", { class: "wl-hero-visual" }),
  );
}

function cycle(): HTMLElement {
  return el(
    "section",
    { class: "wl-section", id: "learn-cycle", "aria-labelledby": "wl-cycle-title" },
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
    { class: "wl-section wl-staking", id: "learn-rewards", "aria-labelledby": "wl-staking-title" },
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

/**
 * The molecular primer: the image, the word it stands for, and the one line
 * that keeps the metaphor honest. Every card opens the long form in a dialog.
 */
function primer(): HTMLElement {
  const glyph = el("div", { class: "wl-dialog-glyph", "aria-hidden": "true" });
  const image = el("p", { class: "eyebrow" });
  const term = el("h3", { id: "wl-dialog-term" });
  const line = el("p", { class: "wl-dialog-line" });
  const depth = el("p", { class: "wl-dialog-depth" });
  const phase = el("p", { class: "wl-dialog-phase" });
  const close = el("button", { class: "button ghost", type: "button" }, "Close");
  const dialog = el(
    "dialog",
    { class: "wl-dialog", "aria-labelledby": "wl-dialog-term" },
    el(
      "div",
      { class: "wl-dialog-panel" },
      glyph,
      el("div", { class: "wl-dialog-copy" }, image, term, line, depth, phase),
      el("div", { class: "wl-dialog-actions" }, close),
    ),
  );

  let opener: HTMLElement | null = null;
  const closeDialog = (): void => {
    if (dialog.open && typeof dialog.close === "function") dialog.close();
    else dialog.removeAttribute("open");
  };
  close.addEventListener("click", closeDialog);
  // A click on the backdrop is a click on the dialog itself, not its panel.
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) closeDialog();
  });
  dialog.addEventListener("close", () => opener?.focus());

  function openMolecule(molecule: Molecule, trigger: HTMLElement): void {
    opener = trigger;
    glyph.replaceChildren(moleculeGlyph(molecule.image));
    image.textContent = molecule.image;
    term.textContent = molecule.term;
    line.textContent = molecule.line;
    depth.textContent = molecule.depth;
    phase.textContent = molecule.phase ? `stage · ${molecule.phase}` : "";
    if (typeof dialog.showModal === "function") dialog.showModal();
    else dialog.setAttribute("open", "");
    close.focus();
  }

  const cards = MOLECULES.map((molecule) => {
    const card = el(
      "button",
      { class: "wl-molecule wl-reveal", type: "button", "aria-haspopup": "dialog" },
      el("span", { class: "wl-molecule-art", "aria-hidden": "true" }, moleculeGlyph(molecule.image)),
      el(
        "span",
        { class: "wl-molecule-words" },
        el("span", { class: "wl-molecule-image" }, molecule.image),
        el("span", { class: "wl-molecule-term" }, molecule.term),
      ),
      el("span", { class: "wl-molecule-line" }, molecule.line),
    );
    card.addEventListener("click", () => openMolecule(molecule, card));
    return el("li", {}, card);
  });

  return el(
    "section",
    { class: "wl-section wl-primer", id: "learn-primer", "aria-labelledby": "learn-primer-title" },
    sectionHead(
      "the primer",
      "learn-primer-title",
      "the chemistry of the money",
      "the image is a handle, never a definition: each card names the product word beside it, and opens the long form.",
    ),
    el("ul", { class: "wl-molecules" }, ...cards),
    dialog,
  );
}

/** The three places money can sit, side by side: they only rhyme. */
function pools(): HTMLElement {
  const rows: Array<[string, string, string, string]> = [
    ["", "stability pool", "market pool", "staking"],
    ["you put in", "the stable unit", "liquidity, or nothing in a minted pool", "a coin note"],
    ["you earn", "seized collateral", "LP fee share, or the routed reward", "the routed reward, by stake"],
    ["paid from", "liquidations", "swap fees", "swap fees"],
    ["risk", "bad liquidations, peg stress", "impermanent loss (LP)", "principal locked 720 blocks"],
    ["exit", "claim or withdraw anytime", "remove liquidity", "thaw after the unbond"],
  ];
  const [head, ...body] = rows;
  return el(
    "section",
    { class: "wl-section", id: "learn-pools", "aria-labelledby": "learn-pools-title" },
    sectionHead(
      "three pools",
      "learn-pools-title",
      "stability, market, stake",
      "they rhyme: a deposit, a share, a pro-rata payout. they share nothing else: different asset, source of yield, risk and unlock.",
    ),
    el(
      "table",
      { class: "wl-compare" },
      el("thead", {}, el("tr", {}, ...head.map((cell) => el("th", {}, cell)))),
      el(
        "tbody",
        {},
        ...body.map((row) =>
          el(
            "tr",
            {},
            ...row.map((cell, index) =>
              index === 0 ? el("th", { scope: "row" }, cell) : el("td", {}, cell),
            ),
          ),
        ),
      ),
    ),
    el(
      "p",
      { class: "wl-note" },
      "the stability pool is the peg's insurance: your deposit absorbs a position that falls under its minimum. the market pool is where a trade happens. staking is the claim on the fee that trade pays. only the stability pool pays you in seized collateral.",
    ),
  );
}

/** Every word the portal uses, from the one glossary it shares. */
function glossarySection(): HTMLElement {
  return el(
    "section",
    { class: "wl-section", id: "learn-glossary", "aria-labelledby": "learn-glossary-title" },
    sectionHead(
      "every word",
      "learn-glossary-title",
      "the glossary",
      "the same definitions the Help menu and each screen's note use.",
    ),
    el(
      "dl",
      { class: "wl-glossary" },
      ...GLOSSARY.map((entry) =>
        el(
          "div",
          { class: "wl-term" },
          el("dt", {}, el("span", { class: "wl-term-word" }, entry.term)),
          el("dd", {}, entry.definition),
        ),
      ),
    ),
  );
}

/** The in-page index. Buttons, not hash links: the router owns the hash. */
function index(stops: Array<[string, string]>): HTMLElement {
  return el(
    "nav",
    { class: "wl-index", "aria-label": "On this page" },
    ...stops.map(([id, label]) => {
      const jump = el("button", { class: "wl-index-link", type: "button" }, label);
      jump.addEventListener("click", () => {
        document.getElementById(id)?.scrollIntoView({
          behavior: prefersReducedMotion() ? "auto" : "smooth",
          block: "start",
        });
      });
      return jump;
    }),
  );
}

function mint(): HTMLElement {
  return el(
    "section",
    { class: "wl-section", id: "learn-sip", "aria-labelledby": "wl-mint-title" },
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
    { class: "wl-card wl-reveal", id: "learn-node" },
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
    { class: "wl-card wl-reveal", id: "learn-travel" },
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

export function mountLearn(root: HTMLElement): () => void {
  const node = nodeCard();
  const jump = el("button", { class: "wl-link", type: "button" }, "run a node");
  jump.addEventListener("click", () => {
    node.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "start" });
  });

  const screen = el(
    "section",
    { class: "wl" },
    hero(jump),
    index([
      ["learn-primer", "primer"],
      ["learn-cycle", "the cycle"],
      ["learn-pools", "three pools"],
      ["learn-rewards", "rewards"],
      ["learn-sip", "first sip"],
      ["learn-node", "the well"],
      ["learn-travel", "travel"],
      ["learn-glossary", "glossary"],
    ]),
    primer(),
    cycle(),
    pools(),
    staking(),
    mint(),
    el("div", { class: "wl-notes" }, node, moveCard()),
    glossarySection(),
    close(),
  );
  root.append(screen);

  // The hero is the same water-lifecycle scene Home mounts; it stops with the
  // screen, as does the caustic light behind the primer.
  const visual = screen.querySelector<HTMLElement>(".wl-hero-visual");
  const stopDroplet = visual ? mountDroplet(visual, { summary: false }) : () => undefined;
  const primerHost = screen.querySelector<HTMLElement>("#learn-primer");
  const stopCaustic = primerHost ? mountCaustic(primerHost) : () => undefined;
  const stopReveals = observeReveals(screen);
  return () => {
    stopDroplet();
    stopCaustic();
    stopReveals();
  };
}
