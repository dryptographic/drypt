import { formatUnits, formatWad, parseWad, policyLabel, shortHex } from "../format";
import { loadHistory } from "../history.ts";
import {
  amm,
  asset,
  fetchBlocks,
  fetchSeries,
  fetchStatus,
  staking,
  type AmmAction,
  type AmmState,
  type AssetSeries,
  type AssetView,
  type BlockWindow,
} from "../rpc";
import type { AmmPoolView, AmmQuote, StakeView, StakingAction, StakingState } from "../sandbox";
import { ensureHoldings, holdingsByAsset, subscribeHoldings, type Holding } from "../holdings.ts";
import {
  addStake,
  frozenCommitments,
  loadStakes,
  removeStake,
  saveStakes,
} from "../stakes.ts";
import { spanLabel, waveElement } from "../wave.ts";
import {
  chainSeries,
  latestMinted,
  loadPriceSamples,
  pricesOf,
  recordPrices,
  savePriceSamples,
  supplySeries,
  walletSeries,
} from "../wave-data.ts";
import {
  latestBySource,
  loadPriceFeed,
  quoteWaves,
  type PriceQuote,
} from "../prices.ts";
import { assetLink, assetScanText, inAppLink, mintMarkSvg, openMark } from "../mint-mark.ts";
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
/** The original venue of every pair. */
const VENUE_DEFAULT = "00".repeat(32);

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
  let busy = false;
  /** Bumped whenever a newer request supersedes an in-flight quote. */
  let generation = 0;
  let debounce: number | undefined;
  const marks = new Map<string, string>();
  /** Marks that failed to open: retried never, shown as unreadable. */
  const unreadableMarks = new Set<string>();

  /** The observatory: the same block window and registry, drawn as waves. */
  type WaveLayer = "supply" | "price" | "flow" | "activity" | "wallet";
  let waveLayer: WaveLayer = "supply";
  let series: AssetSeries[] = [];
  let preview: BlockWindow | null = null;
  let prices = loadPriceSamples();
  let feed: PriceQuote[] = [];
  let feedError: string | null = null;

  const registrySlot = el("div", { class: "slot", "aria-live": "polite" });
  const registryCount = el("h2", {}, "Minted registry");
  const registryTable = el("div", { class: "market-table-host" });
  const waveSlot = el("div", { class: "slot wave-slot" });
  const detailSlot = el("div", { class: "slot" });
  const poolSlot = el("div", { class: "slot", "aria-live": "polite" });
  const quoteSlot = el("div", { class: "slot", "aria-live": "polite" });
  let stakeState: StakingState | null = null;
  /** Why the reward account could not be read, when it could not. */
  let stakeError: string | null = null;
  /** The lane the card shows and stakes into. */
  let stakeAsset = NATIVE;
  /** Picked notes by commitment: whole notes only, several at a time. */
  const stakePicks = new Set<string>();
  /** The stakes this vault has frozen, so their notes cannot be spent. */
  let frozen = loadStakes();
  const stakeSlot = el("div", { class: "slot", "aria-live": "polite" });
  const stakeSearch = el("input", {
    name: "stake-search",
    type: "search",
    placeholder: "Search your coins",
    autocomplete: "off",
    "aria-label": "Search the coins you hold",
  });
  const stakePicker = el("div", { class: "stake-picker" });
  const stakeChosen = el("p", { class: "stake-chosen", "aria-live": "polite" });
  const heightInput = el("input", {
    name: "height",
    value: "0",
    inputmode: "numeric",
    "aria-label": "Block height",
  });
  const stakeButton = el("button", { class: "button", type: "button" }, "Freeze selected");
  const claimAllButton = el("button", { class: "button ghost", type: "button" }, "Claim all");
  const advanceButton = el("button", { class: "button ghost", type: "button" }, "Advance");
  // The stake lane is sandbox accounting until the protocol stake lands: the
  // buttons wait for a readable state instead of firing into a failed load.
  const setStakeButtons = (): void => {
    stakeButton.disabled = stakeState === null || stakePicks.size === 0;
    claimAllButton.disabled = stakeState === null;
    advanceButton.disabled = stakeState === null;
  };
  stakeButton.disabled = true;
  claimAllButton.disabled = true;
  advanceButton.disabled = true;
  // One feedback line per card: a swap refusal must not appear under the
  // liquidity forms (or the reverse).
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });
  const swapFeedback = el("p", { class: "feedback", "aria-live": "polite" });
  const stakeFeedback = el("p", { class: "feedback", "aria-live": "polite" });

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
    placeholder: "amount A",
    inputmode: "decimal",
    "aria-label": "Amount of the first asset",
  });
  const amountB = el("input", {
    name: "amount-b",
    placeholder: "amount B",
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

  /** A quote unit: the native unit, a registered asset, or a feed token like USD. */
  function unitLabel(quote: string): string {
    if (quote === NATIVE) return "drypt";
    return /^[0-9a-f]{64}$/.test(quote) ? symbolOf(quote) : quote;
  }

  function currentPair(): { a: string; b: string } | null {
    if (!assetA.value || !assetB.value || assetA.value === assetB.value) return null;
    return canonical(assetA.value, assetB.value);
  }

  function currentPool(): AmmPoolView | null {
    const pair = currentPair();
    if (!pair) return null;
    const samePair = pools.filter((entry) => entry.pair.a === pair.a && entry.pair.b === pair.b);
    return samePair.find((entry) => entry.venue === VENUE_DEFAULT) ?? samePair[0] ?? null;
  }

  /** Native units per one unit of `id`, through its direct pool with drypt. */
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

  function refuse(into: HTMLElement, text: string): void {
    into.textContent = text;
    into.dataset.tone = "error";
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

  /** Sortable columns: the header carries the arrow and `aria-sort`. */
  type SortKey = "coin" | "symbol" | "issuer" | "minted" | "price" | "pools";
  let sortKey: SortKey = "coin";
  let sortAsc = true;

  function poolsOf(id: string): number {
    return pools.filter((pool) => pool.pair.a === id || pool.pair.b === id).length;
  }

  function wadValue(value: string | null): bigint {
    return value === null ? -1n : BigInt(value);
  }

  /** Registry order for the table; `pools` reads the live pool sandbox. */
  function compare(a: AssetView, b: AssetView): number {
    const direction = sortAsc ? 1 : -1;
    switch (sortKey) {
      case "coin":
        return direction * a.name.localeCompare(b.name);
      case "symbol":
        return direction * a.symbol.localeCompare(b.symbol);
      case "issuer":
        return direction * (a.policy[0] ?? "").localeCompare(b.policy[0] ?? "");
      case "minted": {
        const left = BigInt(a.minted);
        const right = BigInt(b.minted);
        return direction * (left === right ? 0 : left < right ? -1 : 1);
      }
      case "price": {
        const left = wadValue(priceInNative(a.id));
        const right = wadValue(priceInNative(b.id));
        return direction * (left === right ? 0 : left < right ? -1 : 1);
      }
      case "pools":
        return direction * (poolsOf(a.id) - poolsOf(b.id));
    }
  }

  function sortHead(label: string, key: SortKey, numeric = false): HTMLElement {
    const active = sortKey === key;
    const head = el("th", {
      scope: "col",
      "aria-sort": active ? (sortAsc ? "ascending" : "descending") : "none",
      ...(numeric ? { class: "num" } : {}),
    });
    const button = el("button", { class: "sort", type: "button" }, label);
    if (active) {
      button.append(el("span", { class: "sort-arrow", "aria-hidden": "true" }, sortAsc ? "↑" : "↓"));
    }
    button.addEventListener("click", () => {
      if (sortKey === key) sortAsc = !sortAsc;
      else {
        sortKey = key;
        sortAsc = true;
      }
      renderRegistry();
    });
    head.append(button);
    return head;
  }

  function select(entry: AssetView): void {
    selected = entry.id;
    renderRegistry();
    renderDetail();
    renderWaves();
    if (registry.some((item) => item.id === NATIVE) && entry.id !== NATIVE) {
      assetA.value = entry.id;
      assetB.value = NATIVE;
      fillFrom();
      renderPool();
      scheduleQuote();
    }
  }

  function markCell(entry: AssetView): HTMLElement {
    const slot = el("span", { class: "market-row-mark", "aria-hidden": "true" });
    const cached = marks.get(entry.id);
    if (cached) slot.append(el("img", { src: cached, alt: "" }));
    else if (entry.mark && !unreadableMarks.has(entry.id)) {
      slot.append(el("span", { class: "pulse" }));
    } else {
      slot.append(el("span", { class: "mark-letter" }, entry.symbol.slice(0, 1)));
    }
    return slot;
  }

  function renderRegistry(): void {
    if (registry.length === 0) {
      // `load` owns the in-flight spinner; reaching here empty means the
      // registry really is empty: say so instead of spinning forever.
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
    const matching = registry
      .filter(
        (entry) =>
          !query ||
          entry.name.toLowerCase().includes(query) ||
          entry.symbol.toLowerCase().includes(query) ||
          entry.id.includes(query),
      )
      .sort(compare);
    const body = el("tbody");
    if (matching.length === 0) {
      body.append(
        el("tr", {}, el("td", { colspan: "6", class: "empty" }, "No coin matches that search.")),
      );
    }
    for (const entry of matching) {
      const price = priceInNative(entry.id);
      const name = el(
        "button",
        { class: "market-row-name", type: "button", "aria-pressed": String(selected === entry.id) },
        entry.name,
      );
      name.addEventListener("click", () => select(entry));
      const row = el("tr", selected === entry.id ? { class: "selected" } : {});
      // The id is the way to one coin's own page; the row click still selects.
      const page = el(
        "a",
        { class: "market-card-id", href: `#/asset/${entry.id}`, title: "Open this coin's page" },
        shortHex(entry.id),
      );
      page.addEventListener("click", (event) => event.stopPropagation());
      row.append(
        el(
          "td",
          {},
          el("div", { class: "market-coin" }, markCell(entry), el("div", {}, name, page)),
        ),
        el("td", { class: "symbol" }, entry.symbol),
        el("td", { class: "issuer" }, policyLabel(entry.policy, entry.threshold)),
        el("td", { class: "num" }, entry.id === NATIVE ? "native unit" : entry.minted),
        el("td", { class: "num price" }, price === null ? "no market" : `${shortWad(price)} drypt`),
        el("td", { class: "num" }, String(poolsOf(entry.id))),
      );
      // The name button is the keyboard path; the whole row follows the mouse.
      row.addEventListener("click", (event) => {
        if (event.target !== name) select(entry);
      });
      body.append(row);
    }
    registryCount.textContent = `Minted registry · ${registry.length}`;
    registryTable.replaceChildren(
      el(
        "table",
        { class: "market-table" },
        el("caption", { class: "sr-only" }, "Every minted coin on this node, sortable by column"),
        el(
          "thead",
          {},
          el(
            "tr",
            {},
            sortHead("Coin", "coin"),
            sortHead("Symbol", "symbol"),
            sortHead("Issuer", "issuer"),
            sortHead("Minted", "minted", true),
            sortHead("Price", "price", true),
            sortHead("Pools", "pools", true),
          ),
        ),
        body,
      ),
    );
    if (!registrySlot.contains(searchInput)) {
      registrySlot.replaceChildren(
        el(
          "section",
          { class: "card market-table-card" },
          el(
            "header",
            { class: "market-head" },
            el(
              "div",
              {},
              registryCount,
              el("p", { class: "card-note" }, "Every coin this node knows: what was minted, what the pools say it is worth, and where it trades. Select a coin for its detail."),
            ),
            searchInput,
          ),
          registryTable,
        ),
      );
    }
  }

  /**
   * One observatory panel, five switchable layers over the same data: minted
   * supply per asset, recorded pool prices, the chain's net flow and activity,
   * and this wallet's own flow. Nothing is invented where a layer has no data.
   */
  function renderWaves(): void {
    const layers: Array<[WaveLayer, string]> = [
      ["supply", "Supply"],
      ["price", "Pool price"],
      ["flow", "Chain flow"],
      ["activity", "Block activity"],
      ["wallet", "Your flow"],
    ];
    const tabs = el("div", { class: "wave-layers", role: "tablist", "aria-label": "Wave layer" });
    for (const [id, label] of layers) {
      const tab = el(
        "button",
        {
          class: "wave-layer",
          type: "button",
          role: "tab",
          id: `wave-tab-${id}`,
          "aria-controls": "wave-panel",
          "data-layer": id,
          "aria-selected": String(waveLayer === id),
          tabindex: waveLayer === id ? "0" : "-1",
        },
        label,
      );
      tab.addEventListener("click", () => {
        waveLayer = id;
        renderWaves();
        // The panel is rebuilt, so the clicked tab is a new node: keep focus
        // on the selected layer instead of dropping it to the body.
        waveSlot.querySelector<HTMLElement>(`[data-layer="${id}"]`)?.focus();
      });
      tabs.append(tab);
    }
    tabs.addEventListener("keydown", (event) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      event.preventDefault();
      const ids = layers.map(([id]) => id);
      const step = event.key === "ArrowRight" ? 1 : ids.length - 1;
      waveLayer = ids[(ids.indexOf(waveLayer) + step) % ids.length];
      renderWaves();
      waveSlot.querySelector<HTMLElement>(`[data-layer="${waveLayer}"]`)?.focus();
    });

    const body = el("div", {
      class: "wave-body",
      id: "wave-panel",
      role: "tabpanel",
      "aria-labelledby": `wave-tab-${waveLayer}`,
      tabindex: "0",
    });
    if (waveLayer === "supply") {
      if (series.length === 0) {
        body.append(el("p", { class: "wave-note" }, "No minted assets on this node yet."));
      }
      for (const entry of series) {
        body.append(
          waveElement(supplySeries(entry), {
            label: `${entry.symbol} · ${formatUnits(latestMinted(entry), entry.decimals)} minted`,
            tone: "mint",
            compact: true,
            format: (value) =>
              formatUnits(BigInt(Math.max(0, Math.round(value))), entry.decimals),
            summary: `${formatUnits(latestMinted(entry), entry.decimals)} ${entry.symbol} minted.`,
            empty: "No timed supply points yet.",
          }),
        );
      }
    } else if (waveLayer === "price") {
      const waves = quoteWaves(prices, feed, NATIVE);
      if (waves.length === 0) {
        body.append(
          el(
            "p",
            { class: "wave-note" },
            "No prices yet: open a pool below, or publish a feed at feeds/prices.json.",
          ),
        );
      }
      for (const wave of waves) {
        body.append(
          waveElement(wave.marks, {
            label: `${symbolOf(wave.asset)} · ${unitLabel(wave.quote)}`,
            tone: "price",
            compact: true,
            format: (value) => value.toFixed(4),
            empty: "Waiting for the next observation.",
          }),
        );
      }
      if (feedError) {
        body.append(el("p", { class: "wave-note" }, `Price feed: ${feedError}`));
      }
      const latest = latestBySource(feed);
      if (latest.length > 0) {
        const now = Date.now();
        const sources = el("ul", { class: "wave-sources" });
        for (const quote of latest) {
          sources.append(
            el(
              "li",
              {},
              `${symbolOf(quote.asset)} ${quote.price} ${unitLabel(quote.quote)} · ${quote.source} · ${spanLabel(quote.at, now)} ago`,
            ),
          );
        }
        body.append(sources);
      }
    } else if (waveLayer === "wallet") {
      const assetId = selected ?? NATIVE;
      body.append(
        waveElement(walletSeries(loadHistory(), assetId), {
          label: `Your flow · ${symbolOf(assetId)}`,
          tone: "wallet",
          summary: "A send pulls the line down; a receive or mint lifts it.",
          empty: "No local activity for this coin yet.",
        }),
      );
    } else {
      const chain = preview ? chainSeries(preview) : { flow: [], activity: [] };
      body.append(
        waveElement(waveLayer === "flow" ? chain.flow : chain.activity, {
          label:
            waveLayer === "flow"
              ? "Chain flow · notes − nullifiers"
              : "Block activity · notes + nullifiers",
          tone: waveLayer === "flow" ? "notes" : "nullifiers",
          summary: "Marks sit where this node first saw a block; drypt headers carry no clock.",
          empty: "No timed blocks yet; this node has not recorded arrival times.",
        }),
      );
    }

    waveSlot.replaceChildren(
      el(
        "section",
        { class: "card wave-panel" },
        el(
          "header",
          { class: "wave-panel-head" },
          el(
            "div",
            {},
            el("p", { class: "eyebrow" }, "Observatory"),
            el("h2", {}, "dryptographi waves"),
          ),
          el(
            "p",
            { class: "card-note" },
            "Droplets, not candles: each mark is one observation on a waterline. Time is when this node first saw the block, never a consensus clock.",
          ),
        ),
        tabs,
        body,
      ),
    );
  }

  /** Reads the chain and registry history behind the waves, without gating the screen. */
  async function loadWaveHistory(): Promise<void> {
    try {
      const status = await fetchStatus();
      const count = Math.min(128, status.height);
      const from = Math.max(1, status.height - count + 1);
      const [nextSeries, window] = await Promise.all([
        fetchSeries(),
        count === 0 ? Promise.resolve(null) : fetchBlocks(from, count),
      ]);
      series = nextSeries;
      preview = window;
      renderWaves();
    } catch {
      // The observatory is not a gate: a node that cannot answer it leaves the
      // rest of the Market working.
    }
  }

  /** Keeps one price mark per change, for the pool-price layer. */
  function samplePrices(): void {
    prices = recordPrices(prices, pricesOf(pools), Date.now());
    savePriceSamples(prices);
  }

  /** Re-reads the pool sandbox so a mark keeps landing while the screen is open. */
  async function refreshPools(): Promise<void> {
    try {
      const state = await amm({ action: "status" });
      pools = state.pools;
      samplePrices();
      if (waveLayer === "price") renderWaves();
    } catch {
      // The observatory is not a gate: a missed beat keeps the marks already drawn.
    }
  }

  /** Loads the public price feed, if a venue published one. */
  async function loadFeed(): Promise<void> {
    const result = await loadPriceFeed("feeds/prices.json");
    feed = result.quotes;
    feedError = result.error;
    if (waveLayer === "price") renderWaves();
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
      ["policy", policyLabel(entry.policy, entry.threshold)],
      ["cap", entry.cap === null ? "unbounded" : entry.cap],
      ["market price", price === null ? "no pool with drypt" : `${formatWad(price)} drypt`],
      ["pools", String(pools.filter((pool) => pool.pair.a === entry.id || pool.pair.b === entry.id).length)],
    ]) {
      stats.append(el("div", { class: "pair" }, el("dt", {}, label), el("dd", {}, value)));
    }
    const markSlot = el("div", { class: "detail-mark" });
    if (entry.mark) {
      const cached = marks.get(entry.id);
      if (cached) {
        markSlot.append(
          el(
            "div",
            { class: "mint-mark small" },
            mintMarkSvg({ link: assetLink(entry.id), scan: assetScanText(entry.id), logo: cached }),
          ),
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
          el(
            "span",
            { class: "chip ok" },
            entry.id === NATIVE ? "native" : entry.policy.length > 0 ? "issued" : "display",
          ),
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
            "No pool for this pair yet. Add liquidity below and you become its first provider: the price is set by the geometric mean of both deposits.",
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
            pool.pool.shares === "0" ? "no liquidity" : "ownerless · sandbox",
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
      ["to the pool", formatWad(quote.lp_fee)],
      [`to ${symbolOf(input)} stakers`, formatWad(quote.reward_fee)],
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

  async function run(action: AmmAction, into: HTMLElement): Promise<void> {
    if (busy) return;
    busy = true;
    for (const button of buttons) button.disabled = true;
    into.textContent = "Running…";
    delete into.dataset.tone;
    generation += 1;
    try {
      const state: AmmState = await amm(action);
      pools = state.pools;
      quote = state.quote;
      quoteError = state.error;
      samplePrices();
      renderPool();
      renderQuote();
      renderRegistry();
      renderDetail();
      renderWaves();
      if (state.error) {
        refuse(into, state.error);
      } else {
        into.textContent = state.event ?? "";
        if (state.event) into.dataset.tone = "ok";
        else delete into.dataset.tone;
        scheduleQuote();
      }
    } catch (error) {
      refuse(into, message(error));
    } finally {
      busy = false;
      for (const button of buttons) button.disabled = false;
    }
  }

  // An armed destructive button belongs to the pair it was armed on.
  let disarmRemoval: () => void = () => {};
  let disarmReset: () => void = () => {};
  for (const select of [assetA, assetB]) {
    select.addEventListener("change", () => {
      disarmRemoval();
      disarmReset();
      fillFrom();
      renderPool();
      scheduleQuote();
    });
  }
  from.addEventListener("change", scheduleQuote);
  amountIn.addEventListener("input", scheduleQuote);
  slippage.addEventListener("input", renderQuote);
  // Coalesce registry rebuilds to one per frame: typing fires faster than
  // the table can be rebuilt, and each rebuild re-sorts every asset.
  let registryFrame = 0;
  searchInput.addEventListener("input", () => {
    if (registryFrame) return;
    registryFrame = requestAnimationFrame(() => {
      registryFrame = 0;
      renderRegistry();
    });
  });

  stakeSearch.addEventListener("input", renderStakePicker);
  stakeButton.addEventListener("click", () => void stakePicked());
  claimAllButton.addEventListener("click", () => void claimAll());
  advanceButton.addEventListener("click", () => {
    const height = Number.parseInt(heightInput.value, 10);
    if (!Number.isSafeInteger(height) || height < 0) {
      return refuse(stakeFeedback, "Block height is a non-negative integer.");
    }
    void runStaking({ action: "advance", height });
  });

  swapButton.addEventListener("click", () => {
    const pair = currentPair();
    if (!pair) return refuse(swapFeedback, "Pick two different assets.");
    const amount = positive(amountIn);
    if (amount === null) return refuse(swapFeedback, "Amount is a positive decimal.");
    const bps = bpsFromPercent(slippage.value);
    if (bps === null) return refuse(swapFeedback, "Slippage is a percent from 0 to 100.");
    void run(
      {
        action: "swap",
        asset_a: pair.a,
        asset_b: pair.b,
        side: from.value === "b" ? "b" : "a",
        amount,
        tolerance_bps: bps,
      },
      swapFeedback,
    );
  });

  addButton.addEventListener("click", () => {
    const pair = currentPair();
    if (!pair) return refuse(feedback, "Pick two different assets.");
    const a = positive(amountA);
    const b = positive(amountB);
    if (a === null || b === null) return refuse(feedback, "Both amounts are positive decimals.");
    void run(
      { action: "add", asset_a: pair.a, asset_b: pair.b, amount_a: a, amount_b: b },
      feedback,
    );
  });

  /** The removal input, or null after reporting why it is not usable. */
  function removal(): { pair: { a: string; b: string }; shares: string } | null {
    const pair = currentPair();
    if (!pair) {
      refuse(feedback, "Pick two different assets.");
      return null;
    }
    const parsed = positive(shares);
    if (parsed === null) {
      refuse(feedback, "Shares are a positive decimal.");
      return null;
    }
    return { pair, shares: parsed };
  }

  disarmRemoval = arm(
    removeButton,
    () => {
      const pending = removal();
      if (pending) {
        void run(
          {
            action: "remove",
            asset_a: pending.pair.a,
            asset_b: pending.pair.b,
            shares: pending.shares,
          },
          feedback,
        );
      }
    },
    "confirm removal",
    () => removal() !== null,
  );

  disarmReset = arm(
    resetButton,
    () => {
      const pair = currentPair();
      if (!pair) {
        refuse(feedback, "Pick two different assets.");
        return;
      }
      void run({ action: "reset", asset_a: pair.a, asset_b: pair.b }, feedback);
    },
    "erase the pool",
    () => currentPair() !== null,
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

  /** An amount in its asset's own decimals, with the asset's label. */
  function amountOf(asset: string, raw: string): string {
    const places = entryOf(asset)?.decimals;
    const value = typeof places === "number" ? formatUnits(BigInt(raw), places) : raw;
    return `${value} ${unitLabel(asset)}`;
  }

  /** The notes held for the selected lane, frozen ones aside. */
  function pickableNotes(): Holding[] {
    const frozenNotes = frozenCommitments(frozen);
    return (holdingsByAsset().get(stakeAsset) ?? []).filter(
      (note) => !frozenNotes.has(note.commitment),
    );
  }

  /**
   * The stake picker: search the coins you hold, pick a lane, tick whole
   * notes. A note is never split, so the picked notes are exactly what locks.
   */
  function renderStakePicker(): void {
    const query = stakeSearch.value.trim().toLowerCase();
    const held = holdingsByAsset();
    const assets = [...held.keys()]
      .map((id) => ({ id, notes: held.get(id) ?? [] }))
      .filter((entry) => {
        const symbol = symbolOf(entry.id).toLowerCase();
        return !query || symbol.includes(query) || entry.id.includes(query);
      })
      .sort((a, b) => symbolOf(a.id).localeCompare(symbolOf(b.id)));
    if (!assets.some((entry) => entry.id === stakeAsset) && assets.length > 0) {
      // The lane's last free note left: follow the list instead of showing
      // an empty picker under a coin nothing can stake.
      stakeAsset = assets[0].id;
      stakePicks.clear();
    }
    const chips = assets.map((entry) => {
      const chip = el(
        "button",
        { class: "stake-asset", type: "button", "aria-pressed": String(entry.id === stakeAsset) },
        symbolOf(entry.id),
        el("span", { class: "stake-asset-count" }, String(entry.notes.length)),
      );
      chip.addEventListener("click", () => {
        stakeAsset = entry.id;
        stakePicks.clear();
        void runStaking({ action: "status", asset: stakeAsset });
        renderStakePicker();
      });
      return chip;
    });
    const pickable = pickableNotes();
    const noteRows = pickable.map((note) => {
      const box = el("input", {
        type: "checkbox",
        "aria-label": `Freeze ${shortHex(note.commitment)}`,
      });
      box.checked = stakePicks.has(note.commitment);
      box.addEventListener("change", () => {
        if (box.checked) stakePicks.add(note.commitment);
        else stakePicks.delete(note.commitment);
        renderChosen(pickable);
      });
      return el(
        "label",
        { class: "stake-note" },
        box,
        el("span", { class: "stake-note-id" }, shortHex(note.commitment)),
        el("span", { class: "stake-note-amount" }, amountOf(note.asset, note.amount)),
      );
    });
    stakePicker.replaceChildren(
      assets.length > 0
        ? el("div", { class: "stake-assets", role: "group", "aria-label": "Your coins" }, ...chips)
        : el("p", { class: "card-note" }, "No opened notes yet: unlock your wallet to stake from it."),
      ...(noteRows.length > 0
        ? noteRows
        : pickable.length === 0 && assets.length > 0
          ? [el("p", { class: "card-note" }, "No free note of this coin: every note is staked.")]
          : []),
    );
    renderChosen(pickable);
  }

  function renderChosen(pickable: Holding[]): void {
    const chosen = pickable.filter((note) => stakePicks.has(note.commitment));
    const total = chosen.reduce((sum, note) => sum + BigInt(note.amount), 0n);
    stakeChosen.textContent =
      chosen.length === 0
        ? "Pick one or more notes: each freezes whole."
        : `${chosen.length} note${chosen.length === 1 ? "" : "s"} · ${amountOf(stakeAsset, total.toString())} freezes`;
    setStakeButtons();
  }

  /**
   * Freezes every picked note, one request each: the sandbox handles one
   * stake per call. The new stake in each answer is the one just created.
   */
  async function stakePicked(): Promise<void> {
    const picked = pickableNotes().filter((note) => stakePicks.has(note.commitment));
    if (picked.length === 0) return refuse(stakeFeedback, "Pick a note to freeze.");
    const before = new Set((stakeState?.stakes ?? []).map((stake) => stake.id));
    let froze = 0;
    for (const note of picked) {
      await runStaking({
        action: "stake",
        asset: stakeAsset,
        amount: note.amount,
        commitment: note.commitment,
        nullifier: note.nullifier,
      });
      const created = stakeState?.stakes.find((stake) => !before.has(stake.id));
      if (!created) continue;
      before.add(created.id);
      frozen = addStake(frozen, {
        id: created.id,
        commitment: note.commitment,
        asset: stakeAsset,
        amount: note.amount,
        stake_height: created.stake_height,
        unlock_height: created.unlock_height,
      });
      froze += 1;
    }
    if (froze === 0) return;
    saveStakes(frozen);
    stakePicks.clear();
    renderStakePicker();
    renderStaking();
  }

  /** Claims every stake of the lane that has something accrued. */
  async function claimAll(): Promise<void> {
    const earning = (stakeState?.stakes ?? []).filter((stake) => BigInt(stake.accrued) > 0n);
    if (earning.length === 0) return refuse(stakeFeedback, "Nothing has accrued in this coin yet.");
    for (const stake of earning) {
      await runStaking({ action: "claim", asset: stakeAsset, id: stake.id });
    }
  }

  /** Thaws one stake and forgets it locally, so its note is spendable again. */
  async function unstakeStake(stake: StakeView): Promise<void> {
    await runStaking({ action: "unstake", asset: stakeAsset, id: stake.id });
    if (stakeState?.stakes.some((entry) => entry.id === stake.id)) return;
    frozen = removeStake(frozen, stake.id);
    saveStakes(frozen);
    renderStakePicker();
  }

  /**
   * The lane's account and stakes. Each row claims its own reward or thaws on
   * its own unlock height; Claim all walks the lane.
   */
  function renderStaking(): void {
    setStakeButtons();
    if (!stakeState) {
      stakeSlot.replaceChildren(
        stakeError
          ? problem("Rewards unreachable", stakeError, () => void load())
          : el("p", { class: "card-note" }, "Reading the reward account…"),
      );
      return;
    }
    const stats = el("dl", { class: "stats" });
    const rows: Array<[string, string]> = [
      ["height", stakeState.height],
      ["coin", symbolOf(stakeAsset)],
      ["staked", formatWad(stakeState.account.staked)],
      ["reward index", formatWad(stakeState.account.index)],
      ["fees routed", formatWad(stakeState.account.deposited)],
      ["claimed", formatWad(stakeState.account.claimed)],
    ];
    for (const [name, value] of rows) {
      stats.append(el("div", { class: "pair" }, el("dt", {}, name), el("dd", {}, value)));
    }
    const stakes = stakeState.stakes.map((stake) => {
      const claim = el("button", { class: "copy", type: "button" }, "claim");
      claim.disabled = BigInt(stake.accrued) === 0n;
      claim.addEventListener("click", () =>
        void runStaking({ action: "claim", asset: stakeAsset, id: stake.id }),
      );
      const thaw = el("button", { class: "copy", type: "button" }, "unstake");
      thaw.disabled = BigInt(stake.unlock_height) > BigInt(stakeState?.height ?? "0");
      thaw.addEventListener("click", () => void unstakeStake(stake));
      return el(
        "div",
        { class: "stake-row" },
        el(
          "div",
          { class: "stake-row-text" },
          el(
            "span",
            {},
            `${shortHex(stake.id)} · ${stake.active ? "earning" : `waits to ${stake.earning_since}`}`,
          ),
          el(
            "span",
            { class: "stake-row-detail" },
            `${formatWad(stake.amount)} · accrued ${formatWad(stake.accrued)} · unlocks ${stake.unlock_height}`,
          ),
        ),
        el("div", { class: "stake-row-actions" }, claim, thaw),
      );
    });
    const tone = stakeState.error ? "error" : stakeState.event ? "ok" : undefined;
    stakeSlot.replaceChildren(
      stats,
      ...(stakes.length > 0 ? stakes : [el("p", { class: "card-note" }, "No stake yet.")]),
      el(
        "p",
        { class: "feedback", ...(tone ? { "data-tone": tone } : {}) },
        stakeState.error ?? stakeState.event ?? "Ready.",
      ),
    );
  }

  async function runStaking(action: StakingAction): Promise<void> {
    try {
      stakeState = await staking(action);
      stakeError = null;
      heightInput.value = stakeState.height;
      renderStaking();
    } catch (error) {
      refuse(stakeFeedback, message(error));
    }
  }

  async function load(): Promise<void> {
    registrySlot.replaceChildren(spinner("Reading the minted registry…"));
    // Three independent sandboxes: one outage must not blank the others.
    const [poolResult, registryResult, stakeResult] = await Promise.allSettled([
      amm({ action: "status" }),
      asset({ action: "status" }),
      staking({ action: "status" }),
    ]);
    if (stakeResult.status === "fulfilled") {
      stakeError = null;
      stakeState = stakeResult.value;
      heightInput.value = stakeState.height;
    } else {
      stakeState = null;
      stakeError = nodeProblem(stakeResult.reason);
    }
    if (poolResult.status === "fulfilled") {
      pools = poolResult.value.pools;
      if (poolResult.value.error) feedback.textContent = poolResult.value.error;
    }
    if (registryResult.status === "fulfilled") {
      registry = registryResult.value.assets;
      fillAssets();
      fillFrom();
      renderRegistry();
    } else {
      registrySlot.replaceChildren(
        problem("Minted registry unreachable", nodeProblem(registryResult.reason), () => void load()),
      );
    }
    samplePrices();
    renderDetail();
    renderPool();
    renderQuote();
    renderStaking();
    renderStakePicker();
    renderWaves();
    scheduleQuote();
    void loadMarks();
    void loadWaveHistory();
    void loadFeed();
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
    registrySlot,
    waveSlot,
    detailSlot,
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Pair"),
      el(
        "p",
        { class: "card-note" },
        "Pools are keyed by the canonical pair, so either order names the same reserves. The pools on this screen are the node's sandbox; the coin page also shows the pools a block enforces.",
      ),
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
      swapFeedback,
      el("div", { class: "actions" }, swapButton),
    ),
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Stake"),
      el(
        "p",
        { class: "card-note" },
        "Freezing a note earns it the fee the pool routes to stakers of its coin. Whole notes freeze, one or several at a time: a staked note is marked frozen in this vault and cannot be sent.",
      ),
      el(
        "details",
        { class: "watch-disclosure stake-disclosure" },
        el("summary", {}, "Stake (sandbox)"),
        el(
          "p",
          { class: "card-note" },
          "Staking on the node is not wired yet: this panel runs the sandbox reward account. Whole notes freeze, one or several at a time. The sandbox advances block height by hand; a node follows the chain.",
        ),
        el(
          "div",
          { class: "form-row" },
          el("label", { class: "field" }, el("span", {}, "Your coins"), stakeSearch),
          el("label", { class: "field" }, el("span", {}, "Block height"), heightInput),
        ),
        stakePicker,
        stakeChosen,
        el("div", { class: "actions" }, stakeButton, claimAllButton, advanceButton),
        stakeFeedback,
        stakeSlot,
      ),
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
  const unsubscribe = subscribeHoldings(renderStakePicker);
  void ensureHoldings().then(renderStakePicker);
  const sampler = window.setInterval(() => void refreshPools(), 30_000);
  return () => {
    unsubscribe();
    window.clearTimeout(debounce);
    window.clearInterval(sampler);
  };
}
