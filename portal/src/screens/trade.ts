import { formatWad, parseWad, shortHex } from "../format";
import { amm, asset, type AmmAction, type AmmState, type AssetView, type HandleEntry } from "../rpc";
import type { AmmPoolView, AmmQuote } from "../sandbox";
import { handleSearch } from "../handle-search.ts";
import { assetLink, inAppLink, mintMarkSvg, openMark } from "../mint-mark.ts";
import {
  arm,
  copyControl,
  el,
  glossaryNote,
  message,
  nodeProblem,
  problem,
  screenHead,
  spinner,
} from "../ui.ts";

const NATIVE = "00".repeat(32);

/** Canonical pair order: the smaller id first, matching the pool key. */
function canonical(a: string, b: string): { a: string; b: string } {
  return a.toLowerCase() <= b.toLowerCase() ? { a, b } : { a: b, b: a };
}

/** Four fractional digits for the hero figure; exact values stay in the stats. */
function shortWad(value: string): string {
  const [whole, fraction = ""] = formatWad(value).split(".");
  const trimmed = fraction.slice(0, 4).replace(/0+$/, "");
  return trimmed ? `${whole}.${trimmed}` : whole;
}

function positive(input: HTMLInputElement): string | null {
  const parsed = parseWad(input.value);
  return parsed === null || parsed === "0" ? null : parsed;
}

/** Percent like `0.5` to basis points, or null outside 0-100 / finer than 2 decimals. */
function bpsFromPercent(raw: string): number | null {
  const value = Number(raw.trim());
  if (!Number.isFinite(value) || value < 0 || value > 100) return null;
  const bps = Math.round(value * 100);
  return Math.abs(value * 100 - bps) < 1e-9 ? bps : null;
}

/** The slippage floor for a quoted output, in base units (rounds down like the node). */
function minOutFor(amountOut: string, bps: number): string {
  return ((BigInt(amountOut) * BigInt(10_000 - bps)) / 10_000n).toString();
}

/** A WAD fraction as a percentage for display. */
function percent(wad: string): string {
  return `${(Number(wad) / 1e16).toFixed(2)}%`;
}

/** PNG bytes to a data URL for an <img>. */
function imageUrl(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return `data:image/png;base64,${btoa(binary)}`;
}

/** The asset a market query names, so a mint mark can deep-link here. */
function requestedAsset(): string | null {
  const query = location.hash.split("?")[1] ?? "";
  const id = new URLSearchParams(query).get("asset");
  return id && /^[0-9a-f]{64}$/i.test(id) ? id.toLowerCase() : null;
}

export function mountTrade(root: HTMLElement): () => void {
  let registry: AssetView[] = [];
  let pools: AmmPoolView[] = [];
  let quote: AmmQuote | null = null;
  let quoteError: string | null = null;
  let selected: string | null = requestedAsset();
  let foundHandle: HandleEntry | null = null;
  let busy = false;
  /** Bumped whenever a newer request supersedes an in-flight quote. */
  let generation = 0;
  let debounce: number | undefined;
  const marks = new Map<string, string>();
  /** Marks that failed to open: retried never, shown as unreadable. */
  const unreadableMarks = new Set<string>();

  const registrySlot = el("div", { class: "slot", "aria-live": "polite" });
  const registryCount = el("h2", {}, "Minted registry");
  const registryGrid = el("div", { class: "market-grid" });
  const detailSlot = el("div", { class: "slot" });
  const handleSlot = el("div", { class: "slot" });
  const poolSlot = el("div", { class: "slot", "aria-live": "polite" });
  const quoteSlot = el("div", { class: "slot", "aria-live": "polite" });
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });

  const searchInput = el("input", {
    name: "search",
    type: "search",
    placeholder: "Search by name, ticker or id",
    autocomplete: "off",
    "aria-label": "Search the market",
  });

  const assetA = el("select", { name: "asset-a", "aria-label": "First asset" });
  const assetB = el("select", { name: "asset-b", "aria-label": "Second asset" });
  const from = el("select", { name: "from", "aria-label": "Swap from" });
  const amountIn = el("input", {
    name: "amount-in",
    value: "1",
    inputmode: "decimal",
    "aria-label": "Amount in",
  });
  const slippage = el("input", {
    name: "slippage",
    value: "0.5",
    inputmode: "decimal",
    "aria-label": "Slippage tolerance percent",
  });
  const amountA = el("input", {
    name: "amount-a",
    value: "100",
    inputmode: "decimal",
    "aria-label": "Amount of the first asset",
  });
  const amountB = el("input", {
    name: "amount-b",
    value: "100",
    inputmode: "decimal",
    "aria-label": "Amount of the second asset",
  });
  const shares = el("input", {
    name: "shares",
    value: "10",
    inputmode: "decimal",
    "aria-label": "Shares",
  });
  const amountALabel = el("span", {}, "Amount A");
  const amountBLabel = el("span", {}, "Amount B");

  const swapButton = el("button", { class: "button", type: "button" }, "Swap");
  const addButton = el("button", { class: "button ghost", type: "button" }, "Add liquidity");
  const removeButton = el("button", { class: "button ghost", type: "button" }, "Remove liquidity");
  const resetButton = el("button", { class: "button danger", type: "button" }, "Reset pool");
  const buttons = [swapButton, addButton, removeButton, resetButton];

  function entryOf(id: string): AssetView | null {
    return registry.find((entry) => entry.id === id) ?? null;
  }

  function symbolOf(id: string): string {
    return entryOf(id)?.symbol ?? shortHex(id);
  }

  function currentPair(): { a: string; b: string } | null {
    if (!assetA.value || !assetB.value || assetA.value === assetB.value) return null;
    return canonical(assetA.value, assetB.value);
  }

  function currentPool(): AmmPoolView | null {
    const pair = currentPair();
    if (!pair) return null;
    return pools.find((entry) => entry.pair.a === pair.a && entry.pair.b === pair.b) ?? null;
  }

  /** Native units per one unit of `id`, through its direct pool with DRYPT. */
  function priceInNative(id: string): string | null {
    if (id === NATIVE) return (10n ** 18n).toString();
    const pool = pools.find(
      (entry) =>
        (entry.pair.a === id && entry.pair.b === NATIVE) ||
        (entry.pair.a === NATIVE && entry.pair.b === id),
    );
    if (!pool) return null;
    const assetReserve = pool.pair.a === id ? BigInt(pool.pool.a) : BigInt(pool.pool.b);
    const nativeReserve = pool.pair.a === id ? BigInt(pool.pool.b) : BigInt(pool.pool.a);
    if (assetReserve === 0n) return null;
    return ((nativeReserve * 10n ** 18n) / assetReserve).toString();
  }

  function refuse(text: string): void {
    feedback.textContent = text;
    feedback.dataset.tone = "error";
  }

  function fillAssets(): void {
    for (const select of [assetA, assetB]) {
      const previous = select.value;
      select.replaceChildren(
        ...registry.map((entry) => el("option", { value: entry.id }, `${entry.symbol} · ${entry.name}`)),
      );
      if (registry.some((entry) => entry.id === previous)) select.value = previous;
    }
    if (assetA.value === assetB.value && registry.length > 1) {
      assetB.value = registry.find((entry) => entry.id !== assetA.value)?.id ?? assetB.value;
    }
    if (selected && registry.some((entry) => entry.id === selected)) {
      assetA.value = selected;
      assetB.value = NATIVE === selected ? registry.find((entry) => entry.id !== selected)?.id ?? assetB.value : NATIVE;
    }
  }

  /** The direction select follows the canonical pair, so its values are sides. */
  function fillFrom(): void {
    const pair = currentPair();
    const previous = from.value;
    from.replaceChildren();
    if (!pair) return;
    for (const side of ["a", "b"] as const) {
      from.append(el("option", { value: side }, symbolOf(side === "a" ? pair.a : pair.b)));
    }
    if (previous === "a" || previous === "b") from.value = previous;
  }

  function renderRegistry(): void {
    if (registry.length === 0) {
      // `load` owns the in-flight spinner; reaching here empty means the
      // registry really is empty - say so instead of spinning forever.
      registrySlot.replaceChildren(
        el(
          "section",
          { class: "card" },
          el("h2", {}, "No coins yet"),
          el(
            "p",
            { class: "card-note" },
            "This node's registry is empty. Create a coin on the Create screen, or check that you are dialing the node you meant in Settings.",
          ),
        ),
      );
      return;
    }
    const query = searchInput.value.trim().toLowerCase();
    const matching = registry.filter(
      (entry) =>
        !query ||
        entry.name.toLowerCase().includes(query) ||
        entry.symbol.toLowerCase().includes(query) ||
        entry.id.includes(query),
    );
    const cards = matching.map((entry) => {
      const price = priceInNative(entry.id);
      const card = el(
        "button",
        { class: `market-card${selected === entry.id ? " selected" : ""}`, type: "button" },
        el("span", { class: "market-card-head" }, el("span", { class: "asset-symbol" }, entry.symbol)),
        el("span", { class: "asset-name" }, entry.name),
        el("span", { class: "market-card-id" }, shortHex(entry.id)),
        el(
          "span",
          { class: "market-card-stats" },
          el("span", {}, entry.id === NATIVE ? "native unit" : `minted ${entry.minted}`),
          el("span", { class: "market-price" }, price === null ? "no market" : `${shortWad(price)} DRYPT`),
        ),
      );
      const markSlot = el("span", { class: "market-card-mark" });
      const cached = marks.get(entry.id);
      if (cached) markSlot.append(el("img", { src: cached, alt: "" }));
      else if (entry.mark && !unreadableMarks.has(entry.id))
        markSlot.append(el("span", { class: "pulse", "aria-hidden": "true" }));
      else markSlot.append(el("span", { class: "mark-letter", "aria-hidden": "true" }, entry.symbol.slice(0, 1)));
      card.prepend(markSlot);
      card.addEventListener("click", () => {
        selected = entry.id;
        renderRegistry();
        renderDetail();
        if (registry.some((entry) => entry.id === NATIVE) && entry.id !== NATIVE) {
          assetA.value = entry.id;
          assetB.value = NATIVE;
          fillFrom();
          renderPool();
          scheduleQuote();
        }
      });
      return card;
    });
    registryCount.textContent = `Minted registry · ${registry.length}`;
    registryGrid.replaceChildren(
      ...(matching.length === 0
        ? [el("div", { class: "empty" }, "No coin matches that search.")]
        : cards),
    );
    if (!registrySlot.contains(searchInput)) {
      registrySlot.replaceChildren(
        el(
          "section",
          { class: "card market-card-list-card" },
          el(
            "header",
            { class: "market-head" },
            el(
              "div",
              {},
              registryCount,
              el("p", { class: "card-note" }, "Every coin this node knows. Search, inspect, then trade."),
            ),
            searchInput,
          ),
          registryGrid,
        ),
      );
    }
  }

  function renderDetail(): void {
    const entry = selected ? entryOf(selected) : null;
    if (!entry) {
      detailSlot.replaceChildren();
      return;
    }
    const stats = el("dl", { class: "stats" });
    const price = priceInNative(entry.id);
    for (const [label, value] of [
      ["asset id", shortHex(entry.id)],
      ["minted", entry.minted],
      ["issuer", entry.issuer ? shortHex(entry.issuer) : "none"],
      ["market price", price === null ? "no pool with DRYPT" : `${formatWad(price)} DRYPT`],
      ["pools", String(pools.filter((pool) => pool.pair.a === entry.id || pool.pair.b === entry.id).length)],
    ]) {
      stats.append(el("div", { class: "pair" }, el("dt", {}, label), el("dd", {}, value)));
    }
    const markSlot = el("div", { class: "detail-mark" });
    if (entry.mark) {
      const cached = marks.get(entry.id);
      if (cached) {
        markSlot.append(
          el("div", { class: "mint-mark small" }, mintMarkSvg({ link: assetLink(entry.id), logo: cached })),
        );
      } else if (unreadableMarks.has(entry.id)) {
        markSlot.append(el("div", { class: "empty" }, "The mark could not be opened."));
      } else {
        markSlot.append(spinner("Opening the mark…"));
      }
    } else {
      markSlot.append(el("div", { class: "empty" }, "No official mark."));
    }
    detailSlot.replaceChildren(
      el(
        "article",
        { class: "card market-detail" },
        el(
          "header",
          { class: "pool-head" },
          el(
            "div",
            {},
            el("p", { class: "eyebrow" }, "Asset"),
            el("h2", {}, `${entry.symbol} · ${entry.name}`),
          ),
          el("span", { class: "chip ok" }, entry.id === NATIVE ? "native" : entry.issuer ? "issued" : "display"),
        ),
        el(
          "div",
          { class: "detail-body" },
          markSlot,
          el(
            "div",
            {},
            stats,
            el(
              "div",
              { class: "actions" },
              copyControl(assetLink(entry.id), "Copy the asset link"),
              copyControl(inAppLink(entry.id), "Copy the in-app link"),
            ),
          ),
        ),
      ),
    );
  }

  function renderPool(): void {
    const pair = currentPair();
    if (!pair) {
      const copy =
        registry.length < 2
          ? "There is only one coin so far. Mint another on the Create screen to open a market."
          : "Pick two different coins to read or open a market.";
      poolSlot.replaceChildren(
        el("section", { class: "card pool-card" }, el("h2", {}, "Market"), el("p", { class: "card-note" }, copy)),
      );
      amountALabel.textContent = "Amount A";
      amountBLabel.textContent = "Amount B";
      return;
    }

    amountALabel.textContent = `Amount ${symbolOf(pair.a)}`;
    amountBLabel.textContent = `Amount ${symbolOf(pair.b)}`;

    const pool = currentPool();
    if (!pool) {
      poolSlot.replaceChildren(
        el(
          "section",
          { class: "card pool-card" },
          el(
            "header",
            { class: "pool-head" },
            el(
              "div",
              {},
              el("p", { class: "eyebrow" }, `${symbolOf(pair.a)} / ${symbolOf(pair.b)}`),
              el("p", { class: "hero-number" }, "–"),
            ),
            el("span", { class: "chip idle" }, "no market"),
          ),
          el(
            "p",
            { class: "card-note" },
            "No pool for this pair yet. Add liquidity below and you become its first provider - the price is set by the geometric mean of both deposits.",
          ),
        ),
      );
      return;
    }

    const a = BigInt(pool.pool.a);
    const b = BigInt(pool.pool.b);
    const total = a + b;
    const fill = total === 0n ? 0 : Number((a * 10_000n) / total) / 100;
    const gauge = el(
      "div",
      { class: "gauge", "aria-hidden": "true" },
      el("div", { class: `gauge-fill ${total === 0n ? "idle" : "ok"}`, style: `width:${fill}%` }),
    );

    const stats = el("dl", { class: "stats" });
    const rows: Array<[string, string]> = [
      [`reserve ${symbolOf(pair.a)}`, formatWad(pool.pool.a)],
      [`reserve ${symbolOf(pair.b)}`, formatWad(pool.pool.b)],
      ["LP shares", formatWad(pool.pool.shares)],
      [
        `price · ${symbolOf(pair.b)} per ${symbolOf(pair.a)}`,
        pool.price === null ? "n/a" : formatWad(pool.price),
      ],
    ];
    for (const [name, value] of rows) {
      stats.append(el("div", { class: "pair" }, el("dt", {}, name), el("dd", {}, value)));
    }

    poolSlot.replaceChildren(
      el(
        "article",
        { class: "card pool-card" },
        el(
          "header",
          { class: "pool-head" },
          el(
            "div",
            {},
            el("p", { class: "eyebrow" }, `${symbolOf(pair.a)} / ${symbolOf(pair.b)}`),
            el("p", { class: "hero-number" }, pool.price === null ? "–" : shortWad(pool.price)),
          ),
          el(
            "span",
            { class: `chip ${pool.pool.shares === "0" ? "idle" : "ok"}` },
            pool.pool.shares === "0" ? "no liquidity" : "ownerless",
          ),
        ),
        gauge,
        el(
          "p",
          { class: "gauge-legend" },
          `${symbolOf(pair.a)} ${formatWad(pool.pool.a)} · ${symbolOf(pair.b)} ${formatWad(pool.pool.b)}`,
        ),
        stats,
      ),
    );
  }

  function renderQuote(): void {
    const pair = currentPair();
    if (!pair) {
      quoteSlot.replaceChildren(el("p", { class: "card-note" }, "Pick a pair to preview a swap."));
      return;
    }
    const input = from.value === "b" ? pair.b : pair.a;
    const output = from.value === "b" ? pair.a : pair.b;
    if (quoteError) {
      quoteSlot.replaceChildren(el("p", { class: "card-note" }, quoteError));
      return;
    }
    if (!quote) {
      quoteSlot.replaceChildren(el("p", { class: "card-note" }, "Enter an amount to preview."));
      return;
    }
    const bps = bpsFromPercent(slippage.value);
    const stats = el("dl", { class: "stats" });
    const rows: Array<[string, string]> = [
      [`${symbolOf(input)} in`, formatWad(quote.amount_in)],
      [`${symbolOf(output)} out`, formatWad(quote.amount_out)],
      ["fee", formatWad(quote.fee)],
      ["price impact", percent(quote.price_impact)],
      ["min out", bps === null ? "–" : formatWad(minOutFor(quote.amount_out, bps))],
    ];
    for (const [name, value] of rows) {
      stats.append(el("div", { class: "pair" }, el("dt", {}, name), el("dd", {}, value)));
    }
    quoteSlot.replaceChildren(
      el("p", { class: "eyebrow" }, `Quote · ${symbolOf(input)} → ${symbolOf(output)}`),
      stats,
      bps === null
        ? el("p", { class: "feedback", "data-tone": "error" }, "Slippage is a percent from 0 to 100.")
        : el("p", { class: "card-note" }, `Slippage ${(bps / 100).toFixed(2)}% · the node enforces the floor.`),
    );
  }

  async function refreshQuote(): Promise<void> {
    const pair = currentPair();
    const amount = parseWad(amountIn.value);
    if (!pair || amount === null || amount === "0") {
      quote = null;
      quoteError = null;
      renderQuote();
      return;
    }
    const request = ++generation;
    try {
      const state = await amm({
        action: "quote",
        asset_a: pair.a,
        asset_b: pair.b,
        side: from.value === "b" ? "b" : "a",
        amount,
      });
      if (request !== generation) return;
      pools = state.pools;
      quote = state.quote;
      quoteError = state.error;
      renderPool();
      renderQuote();
    } catch (error) {
      if (request !== generation) return;
      quote = null;
      quoteError = message(error);
      renderQuote();
    }
  }

  function scheduleQuote(): void {
    window.clearTimeout(debounce);
    debounce = window.setTimeout(() => void refreshQuote(), 220);
  }

  async function run(action: AmmAction): Promise<void> {
    if (busy) return;
    busy = true;
    for (const button of buttons) button.disabled = true;
    feedback.textContent = "Running…";
    delete feedback.dataset.tone;
    generation += 1;
    try {
      const state: AmmState = await amm(action);
      pools = state.pools;
      quote = state.quote;
      quoteError = state.error;
      renderPool();
      renderQuote();
      renderRegistry();
      renderDetail();
      if (state.error) {
        refuse(state.error);
      } else {
        feedback.textContent = state.event ?? "";
        if (state.event) feedback.dataset.tone = "ok";
        else delete feedback.dataset.tone;
        scheduleQuote();
      }
    } catch (error) {
      refuse(message(error));
    } finally {
      busy = false;
      for (const button of buttons) button.disabled = false;
    }
  }

  for (const select of [assetA, assetB]) {
    select.addEventListener("change", () => {
      fillFrom();
      renderPool();
      scheduleQuote();
    });
  }
  from.addEventListener("change", scheduleQuote);
  amountIn.addEventListener("input", scheduleQuote);
  slippage.addEventListener("input", renderQuote);
  searchInput.addEventListener("input", renderRegistry);

  swapButton.addEventListener("click", () => {
    const pair = currentPair();
    if (!pair) return refuse("Pick two different assets.");
    const amount = positive(amountIn);
    if (amount === null) return refuse("Amount is a positive decimal.");
    const bps = bpsFromPercent(slippage.value);
    if (bps === null) return refuse("Slippage is a percent from 0 to 100.");
    void run({
      action: "swap",
      asset_a: pair.a,
      asset_b: pair.b,
      side: from.value === "b" ? "b" : "a",
      amount,
      tolerance_bps: bps,
    });
  });

  addButton.addEventListener("click", () => {
    const pair = currentPair();
    if (!pair) return refuse("Pick two different assets.");
    const a = positive(amountA);
    const b = positive(amountB);
    if (a === null || b === null) return refuse("Both amounts are positive decimals.");
    void run({ action: "add", asset_a: pair.a, asset_b: pair.b, amount_a: a, amount_b: b });
  });

  /** The removal input, or null after reporting why it is not usable. */
  function removal(): { pair: { a: string; b: string }; shares: string } | null {
    const pair = currentPair();
    if (!pair) {
      refuse("Pick two different assets.");
      return null;
    }
    const parsed = positive(shares);
    if (parsed === null) {
      refuse("Shares are a positive decimal.");
      return null;
    }
    return { pair, shares: parsed };
  }

  arm(
    removeButton,
    () => {
      const pending = removal();
      if (pending) {
        void run({
          action: "remove",
          asset_a: pending.pair.a,
          asset_b: pending.pair.b,
          shares: pending.shares,
        });
      }
    },
    "confirm removal",
    () => removal() !== null,
  );

  arm(
    resetButton,
    () => {
      const pair = currentPair();
      void run(pair ? { action: "reset", asset_a: pair.a, asset_b: pair.b } : { action: "reset" });
    },
    "erase the pool",
  );

  /** Decrypts every mark once and refreshes the cards that show it. */
  async function loadMarks(): Promise<void> {
    let changed = false;
    for (const entry of registry) {
      if (!entry.mark || marks.has(entry.id) || unreadableMarks.has(entry.id)) continue;
      const bytes = await openMark(entry.id, entry.mark.sealed);
      if (bytes) {
        marks.set(entry.id, imageUrl(bytes));
        changed = true;
      } else {
        // A mark that never opens must not spin forever on every render.
        unreadableMarks.add(entry.id);
        changed = true;
      }
    }
    if (changed) {
      renderRegistry();
      renderDetail();
    }
  }

  async function load(): Promise<void> {
    registrySlot.replaceChildren(spinner("Reading the minted registry…"));
    try {
      const [state, registryState] = await Promise.all([
        amm({ action: "status" }),
        asset({ action: "status" }),
      ]);
      registry = registryState.assets;
      fillAssets();
      fillFrom();
      pools = state.pools;
      if (state.error) feedback.textContent = state.error;
      renderRegistry();
      renderDetail();
      renderPool();
      renderQuote();
      scheduleQuote();
      void loadMarks();
    } catch (error) {
      registrySlot.replaceChildren(
        problem("Market unreachable", nodeProblem(error), () => void load()),
      );
    }
  }

  const search = handleSearch((entry) => {
    foundHandle = entry;
    renderHandle();
  });

  function renderHandle(): void {
    if (!foundHandle) {
      handleSlot.replaceChildren();
      return;
    }
    const entry = foundHandle;
    handleSlot.replaceChildren(
      el(
        "div",
        { class: "notice notice-ok" },
        el("strong", {}, `@${entry.handle}`),
        el("span", {}, "Their receiving address. Paste it into the Wallet's Send form."),
        el(
          "div",
          { class: "note-row" },
          el("code", { title: entry.address.view_pk }, `view ${shortHex(entry.address.view_pk)}`),
          copyControl(entry.address.view_pk, "Copy the view key"),
        ),
        el(
          "div",
          { class: "note-row" },
          el("code", { title: entry.address.spend_pk }, `spend ${shortHex(entry.address.spend_pk)}`),
          copyControl(entry.address.spend_pk, "Copy the spend key"),
        ),
      ),
    );
  }

  root.append(
    screenHead(
      "Market",
      "The drypt market",
      glossaryNote(
        "Every minted coin, what its market says it is worth, and an ownerless pool to swap in. Prices are exact 256-bit math, and every swap carries a slippage floor.",
        ["pool", "asset", "issuer"],
      ),
      "sandbox",
    ),
    el("section", { class: "card form" }, el("h2", {}, "Find someone"), search, handleSlot),
    registrySlot,
    detailSlot,
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Pair"),
      el("p", { class: "card-note" }, "Pools are keyed by the canonical pair, so either order names the same reserves."),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Asset A"), assetA),
        el("label", { class: "field" }, el("span", {}, "Asset B"), assetB),
      ),
    ),
    poolSlot,
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Swap"),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "From"), from),
        el("label", { class: "field" }, el("span", {}, "Amount"), amountIn),
        el("label", { class: "field" }, el("span", {}, "Slippage %"), slippage),
      ),
      quoteSlot,
      el("div", { class: "actions" }, swapButton),
    ),
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Liquidity"),
      el(
        "p",
        { class: "card-note" },
        "A pair with no market opens when the first provider deposits both sides. Later deposits keep the price and mint shares.",
      ),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, amountALabel, amountA),
        el("label", { class: "field" }, amountBLabel, amountB),
      ),
      el("div", { class: "actions" }, addButton),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Shares"), shares),
      ),
      el("div", { class: "actions" }, removeButton),
      el(
        "div",
        { class: "action-group" },
        el("p", { class: "action-label" }, "Irreversible"),
        el("div", { class: "actions" }, resetButton),
      ),
      feedback,
    ),
  );

  renderPool();
  renderQuote();
  void load();
  return () => window.clearTimeout(debounce);
}
