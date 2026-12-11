import { formatWad, parseWad } from "../format";
import { amm, type AmmAction, type AmmState } from "../rpc";
import { el, message, problem, screenHead, spinner } from "../ui";

type Control = { label: string; build: () => AmmAction | string };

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

export function mountTrade(root: HTMLElement): () => void {
  const stateSlot = el("div", { class: "slot", "aria-live": "polite" });
  const amountA = el("input", { name: "amount-a", value: "100", inputmode: "decimal", "aria-label": "Amount A" });
  const amountB = el("input", { name: "amount-b", value: "100", inputmode: "decimal", "aria-label": "Amount B" });
  const amountIn = el("input", { name: "amount-in", value: "1", inputmode: "decimal", "aria-label": "Amount in" });
  const minOut = el("input", { name: "min-out", value: "0", inputmode: "decimal", "aria-label": "Minimum out" });
  const shares = el("input", { name: "shares", value: "10", inputmode: "decimal", "aria-label": "Shares" });
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });
  const actions = el("div", { class: "actions" });

  function swap(side: "a" | "b"): AmmAction | string {
    const amount = positive(amountIn);
    if (amount === null) return "Amount in is a positive decimal.";
    const min = parseWad(minOut.value);
    if (min === null) return "Minimum out is a decimal like 0 or 0.9.";
    return { action: "swap", side, amount, min_out: min };
  }

  const controls: Control[] = [
    {
      label: "Add liquidity",
      build: () => {
        const a = positive(amountA);
        const b = positive(amountB);
        if (a === null || b === null) return "Amounts are positive decimals like 100 or 12.5.";
        return { action: "add", amount_a: a, amount_b: b };
      },
    },
    { label: "Swap A → B", build: () => swap("a") },
    { label: "Swap B → A", build: () => swap("b") },
    {
      label: "Remove liquidity",
      build: () => {
        const parsed = positive(shares);
        return parsed === null ? "Shares are a positive decimal like 10." : { action: "remove", shares: parsed };
      },
    },
    { label: "Reset pool", build: () => ({ action: "reset" }) },
  ];

  let busy = false;

  const buttons = controls.map((control) => {
    const button = el("button", { class: "button ghost", type: "button" }, control.label);
    button.addEventListener("click", () => {
      const payload = control.build();
      if (typeof payload === "string") {
        feedback.textContent = payload;
        feedback.dataset.tone = "error";
        return;
      }
      void run(payload);
    });
    actions.append(button);
    return button;
  });

  function show(state: AmmState): void {
    stateSlot.replaceChildren(stateView(state));
    if (state.error) {
      feedback.textContent = state.error;
      feedback.dataset.tone = "error";
    } else {
      feedback.textContent = state.event ?? "";
      if (state.event) feedback.dataset.tone = "ok";
      else delete feedback.dataset.tone;
    }
  }

  async function run(action: AmmAction): Promise<void> {
    if (busy) return;
    busy = true;
    for (const button of buttons) button.disabled = true;
    feedback.textContent = "Running…";
    delete feedback.dataset.tone;
    try {
      show(await amm(action));
    } catch (error) {
      feedback.textContent = message(error);
      feedback.dataset.tone = "error";
    } finally {
      busy = false;
      for (const button of buttons) button.disabled = false;
    }
  }

  async function load(): Promise<void> {
    stateSlot.replaceChildren(spinner("Reading the pool…"));
    try {
      stateSlot.replaceChildren(stateView(await amm({ action: "status" })));
    } catch (error) {
      stateSlot.replaceChildren(problem("Pool unreachable", message(error), () => void load()));
    }
  }

  root.append(
    screenHead(
      "Trade",
      "The pool, ownerless",
      "Constant product, 0.3% to liquidity providers, and a slippage bound every swap must respect.",
    ),
    stateSlot,
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Pool desk"),
      el(
        "p",
        { class: "card-note" },
        "The pool is accounting without an owner: shares are the claim, and every product uses exact 256-bit math.",
      ),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Amount A"), amountA),
        el("label", { class: "field" }, el("span", {}, "Amount B"), amountB),
      ),
      el("div", { class: "actions" }, buttons[0]),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Amount in"), amountIn),
        el("label", { class: "field" }, el("span", {}, "Min out"), minOut),
      ),
      el("div", { class: "actions" }, buttons[1], buttons[2]),
      el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Shares"), shares)),
      el("div", { class: "actions" }, buttons[3], buttons[4]),
      feedback,
    ),
  );

  void load();
  return () => undefined;
}

function stateView(state: AmmState): HTMLElement {
  const pool = state.pool;
  const a = BigInt(pool.a);
  const b = BigInt(pool.b);
  const total = a + b;
  const fill = total === 0n ? 0 : Number((a * 10_000n) / total) / 100;

  const gauge = el(
    "div",
    { class: "gauge", "aria-hidden": "true" },
    el("div", { class: `gauge-fill ${total === 0n ? "idle" : "ok"}`, style: `width:${fill}%` }),
  );

  const stats = el("dl", { class: "stats" });
  const pairs: Array<[string, string]> = [
    ["reserve A", formatWad(pool.a)],
    ["reserve B", formatWad(pool.b)],
    ["LP shares", formatWad(pool.shares)],
    ["price · B per A", state.price === null ? "n/a" : formatWad(state.price)],
  ];
  for (const [name, value] of pairs) {
    stats.append(el("div", { class: "pair" }, el("dt", {}, name), el("dd", {}, value)));
  }

  return el(
    "article",
    { class: "card pool-card" },
    el(
      "header",
      { class: "pool-head" },
      el(
        "div",
        {},
        el("p", { class: "eyebrow" }, "Pool · B per A"),
        el("p", { class: "hero-number" }, state.price === null ? "–" : shortWad(state.price)),
      ),
      el("span", { class: `chip ${pool.shares === "0" ? "idle" : "ok"}` }, pool.shares === "0" ? "no liquidity" : "ownerless"),
    ),
    gauge,
    el("p", { class: "gauge-legend" }, `A ${formatWad(pool.a)} · B ${formatWad(pool.b)}`),
    stats,
  );
}
