import { formatWad, parseWad, shortHex } from "../format";
import { amm, asset, type AmmAction, type AmmState } from "../rpc";
import type { AmmPoolView, AmmQuote, AssetView } from "../sandbox";
import { arm, el, glossaryNote, message, nodeProblem, problem, screenHead, spinner } from "../ui";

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

export function mountTrade(root: HTMLElement): () => void {
  let registry: AssetView[] = [];
  let pools: AmmPoolView[] = [];
  let quote: AmmQuote | null = null;
  let quoteError: string | null = null;
  let busy = false;
  /** Bumped whenever a newer request supersedes an in-flight quote. */
  let generation = 0;
  let debounce: number | undefined;

  const poolSlot = el("div", { class: "slot", "aria-live": "polite" });
  const quoteSlot = el("div", { class: "slot", "aria-live": "polite" });
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });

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

  function symbolOf(id: string): string {
    return registry.find((entry) => entry.id === id)?.symbol ?? shortHex(id);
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

  function refuse(text: string): void {
    feedback.textContent = text;
    feedback.dataset.tone = "error";
  }

  function fillAssets(): void {
    for (const select of [assetA, assetB]) {
      const previous = select.value;
      select.replaceChildren(
        ...registry.map((entry) =>
          el("option", { value: entry.id }, `${entry.symbol} · ${entry.name}`),
        ),
      );
      if (registry.some((entry) => entry.id === previous)) select.value = previous;
    }
    if (assetA.value === assetB.value && registry.length > 1) {
      assetB.value = registry.find((entry) => entry.id !== assetA.value)?.id ?? assetB.value;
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

  function renderPool(): void {
    const pair = currentPair();
    if (!pair) {
      const copy =
        registry.length < 2
          ? "Register another asset on the Assets screen to open a pool."
          : "Pick two different assets to read or open a pool.";
      poolSlot.replaceChildren(
        el(
          "section",
          { class: "card pool-card" },
          el("h2", {}, "Pool"),
          el("p", { class: "card-note" }, copy),
        ),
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
            el("span", { class: "chip idle" }, "no pool"),
          ),
          el("p", { class: "card-note" }, "No pool for this pair yet. Adding liquidity opens it."),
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
        : el(
            "p",
            { class: "card-note" },
            `Slippage ${(bps / 100).toFixed(2)}% · the node enforces the floor.`,
          ),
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
      if (state.error) {
        refuse(state.error);
      } else {
        feedback.textContent = state.event ?? "";
        if (state.event) feedback.dataset.tone = "ok";
        else delete feedback.dataset.tone;
        // The pool moved; keep the preview honest against the new reserves.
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

  async function load(): Promise<void> {
    poolSlot.replaceChildren(spinner("Reading the pools…"));
    try {
      const [state, registryState] = await Promise.all([
        amm({ action: "status" }),
        asset({ action: "status" }).catch(() => null),
      ]);
      registry = registryState?.assets ?? [];
      fillAssets();
      fillFrom();
      pools = state.pools;
      if (state.error) feedback.textContent = state.error;
      renderPool();
      renderQuote();
      scheduleQuote();
    } catch (error) {
      poolSlot.replaceChildren(problem("Pools unreachable", nodeProblem(error), () => void load()));
    }
  }

  root.append(
    screenHead(
      "Trade",
      "Pools, ownerless",
      glossaryNote(
        "One constant-product pool per asset pair: 0.3% to liquidity providers, exact 256-bit math, and a slippage floor every swap must respect.",
        ["pool", "asset"],
      ),
    ),
    poolSlot,
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Pair"),
      el(
        "p",
        { class: "card-note" },
        "Pools are keyed by the canonical pair, so either order names the same reserves.",
      ),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Asset A"), assetA),
        el("label", { class: "field" }, el("span", {}, "Asset B"), assetB),
      ),
    ),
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
