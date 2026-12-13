import { formatPercent, formatWad, parseWad } from "../format";
import { vault, type VaultAction, type VaultState } from "../rpc";
import { arm, el, glossaryNote, message, nodeProblem, problem, screenHead, spinner } from "../ui";

/** drypt-stable defaults (Params::default), as percentages. */
const MIN_RATIO = 150;
const LIQUIDATION_RATIO = 120;
const GAUGE_MAX = 300;

type Control = {
  label: string;
  group: "vault" | "pool" | "risk";
  kind?: "primary" | "danger";
  /** Present when the action is irreversible: the second click runs it. */
  confirm?: string;
  build: (amount: string, price: string) => VaultAction | string;
};

function group(label: string, row: HTMLElement): HTMLElement {
  return el("div", { class: "action-group" }, el("p", { class: "action-label" }, label), row);
}

function amountPayload(raw: string): string | null {
  return parseWad(raw);
}

function pricePayload(raw: string): string | null {
  const parsed = parseWad(raw);
  return parsed === null || parsed === "0" ? null : parsed;
}

export function mountVault(root: HTMLElement): () => void {
  const stateSlot = el("div", { class: "slot", "aria-live": "polite" });
  const amount = el("input", { name: "amount", value: "100", inputmode: "decimal", "aria-label": "Amount" });
  const price = el("input", { name: "price", value: "1", inputmode: "decimal", "aria-label": "Price in USD" });
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });
  const actions = el("div", { class: "actions" });

  const controls: Control[] = [
    { label: "Open a vault", group: "vault", build: () => ({ action: "open" }) },
    {
      label: "Add collateral",
      group: "vault",
      build: (rawAmount) => {
        const parsed = amountPayload(rawAmount);
        return parsed === null ? "Amount is a decimal like 100 or 12.5." : { action: "deposit", amount: parsed };
      },
    },
    {
      label: "Borrow DRIP",
      group: "vault",
      kind: "primary",
      build: (rawAmount, rawPrice) => {
        const parsedAmount = amountPayload(rawAmount);
        const parsedPrice = pricePayload(rawPrice);
        if (parsedAmount === null) return "Amount is a decimal like 100 or 12.5.";
        if (parsedPrice === null) return "Price is a positive decimal.";
        return { action: "mint", amount: parsedAmount, price: parsedPrice };
      },
    },
    {
      label: "Repay DRIP",
      group: "vault",
      build: (rawAmount, rawPrice) => {
        const parsedAmount = amountPayload(rawAmount);
        const parsedPrice = pricePayload(rawPrice);
        if (parsedAmount === null) return "Amount is a decimal like 100 or 12.5.";
        if (parsedPrice === null) return "Price is a positive decimal.";
        return { action: "redeem", amount: parsedAmount, price: parsedPrice };
      },
    },
    {
      label: "Earn: deposit DRIP",
      group: "pool",
      build: (rawAmount) => {
        const parsed = amountPayload(rawAmount);
        return parsed === null ? "Amount is a decimal like 100 or 12.5." : { action: "stability", amount: parsed };
      },
    },
    {
      label: "Withdraw pool share",
      group: "pool",
      build: (rawAmount) => {
        const parsed = amountPayload(rawAmount);
        return parsed === null ? "Amount is a decimal like 100 or 12.5." : { action: "unstake", amount: parsed };
      },
    },
    { label: "Claim collateral", group: "pool", build: () => ({ action: "claim" }) },
    {
      label: "Liquidate an unsafe vault",
      group: "risk",
      confirm: "confirm liquidation",
      build: (_rawAmount, rawPrice) => {
        const parsed = pricePayload(rawPrice);
        return parsed === null ? "Price is a positive decimal." : { action: "liquidate", price: parsed };
      },
    },
    {
      label: "Reset the sandbox",
      group: "risk",
      kind: "danger",
      confirm: "erase the sandbox",
      build: () => ({ action: "reset" }),
    },
  ];

  let busy = false;

  const rows: Record<Control["group"], HTMLElement> = {
    vault: el("div", { class: "actions" }),
    pool: el("div", { class: "actions" }),
    risk: el("div", { class: "actions" }),
  };
  actions.append(
    group("Your vault", rows.vault),
    group("Stability pool · earn", rows.pool),
    group("Risky · ask twice", rows.risk),
  );

  const buttons = controls.map((control) => {
    const kind = control.kind === "primary" ? "" : control.kind === "danger" ? " danger" : " ghost";
    const button = el("button", { class: `button${kind}`, type: "button" }, control.label);
    const act = (): void => {
      const payload = control.build(amount.value, price.value);
      if (typeof payload === "string") {
        feedback.textContent = payload;
        feedback.dataset.tone = "error";
        return;
      }
      void run(payload);
    };
    const valid = (): boolean => typeof control.build(amount.value, price.value) !== "string";
    if (control.confirm) arm(button, act, control.confirm, valid);
    else button.addEventListener("click", act);
    rows[control.group].append(button);
    return button;
  });

  function show(state: VaultState): void {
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

  async function run(action: VaultAction): Promise<void> {
    if (busy) return;
    busy = true;
    for (const button of buttons) button.disabled = true;
    feedback.textContent = "Running…";
    delete feedback.dataset.tone;
    try {
      show(await vault(action));
    } catch (error) {
      feedback.textContent = message(error);
      feedback.dataset.tone = "error";
    } finally {
      busy = false;
      for (const button of buttons) button.disabled = false;
    }
  }

  async function load(): Promise<void> {
    stateSlot.replaceChildren(spinner("Reading the engine…"));
    try {
      stateSlot.replaceChildren(stateView(await vault({ action: "status" })));
    } catch (error) {
      stateSlot.replaceChildren(problem("Engine unreachable", nodeProblem(error), () => void load()));
    }
  }

  root.append(
    screenHead(
      "Stable",
      "Borrow the stable unit",
      glossaryNote(
        "DRIP is a dollar-pegged unit you borrow against collateral - a loan against a deposit. Keep it healthy: below 120% it can be liquidated, and you can always repay it to get your collateral back.",
        ["stable unit", "vault"],
      ),
      "sandbox",
    ),
    stateSlot,
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Try the engine"),
      el(
        "p",
        { class: "card-note" },
        "A live sandbox: every button runs the real stable-unit engine on your node. No real money moves.",
      ),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Amount"), amount),
        el("label", { class: "field" }, el("span", {}, "DRIP price (USD)"), price),
      ),
      actions,
      feedback,
    ),
  );

  void load();
  return () => undefined;
}

function stateView(state: VaultState): HTMLElement {
  // WAD ratio -> percentage number: 1.5e18 is 150.
  const ratio = state.ratio === null ? null : Number(BigInt(state.ratio) / 10n ** 16n);
  const tone = ratio === null ? "idle" : ratio < LIQUIDATION_RATIO ? "danger" : ratio < MIN_RATIO ? "warn" : "ok";
  const label =
    ratio === null
      ? state.vault
        ? "no debt"
        : "no vault"
      : ratio < LIQUIDATION_RATIO
        ? "liquidatable"
        : ratio < MIN_RATIO
          ? "below minimum"
          : "healthy";
  const fill = Math.min(ratio ?? 0, GAUGE_MAX) / GAUGE_MAX * 100;

  const gauge = el(
    "div",
    { class: "gauge", "aria-hidden": "true" },
    el("div", { class: `gauge-fill ${tone}`, style: `width:${fill}%` }),
    el("span", { class: "gauge-tick", style: `left:${(LIQUIDATION_RATIO / GAUGE_MAX) * 100}%` }),
    el("span", { class: "gauge-tick", style: `left:${(MIN_RATIO / GAUGE_MAX) * 100}%` }),
  );

  const stats = el("dl", { class: "stats" });
  const pairs: Array<[string, string]> = [
    ["your collateral", state.vault ? formatWad(state.vault.collateral) : "0"],
    ["you owe", state.vault ? formatWad(state.vault.debt) : "0"],
    ["pool DRIP", formatWad(state.pool.stable)],
    ["pool collateral", formatWad(state.pool.collateral)],
    ["your pool DRIP", state.pool_share ? formatWad(state.pool_share.stable) : "0"],
    ["your pool collateral", state.pool_share ? formatWad(state.pool_share.collateral) : "0"],
    ["total DRIP owed", formatWad(state.total_debt)],
    ["DRIP price", `$${formatWad(state.price)}`],
  ];
  for (const [name, value] of pairs) {
    stats.append(el("div", { class: "pair" }, el("dt", {}, name), el("dd", {}, value)));
  }

  return el(
    "article",
    { class: "card vault-card" },
    el(
      "header",
      { class: "vault-head" },
      el(
        "div",
        {},
        el("p", { class: "eyebrow" }, "Vault 1 · collateral ratio"),
        el("p", { class: "hero-number" }, formatPercent(state.ratio)),
      ),
      el("span", { class: `chip ${tone}` }, label),
    ),
    gauge,
    el("p", { class: "gauge-legend" }, `liquidated below ${LIQUIDATION_RATIO}% · ${MIN_RATIO}% is the safe minimum`),
    stats,
  );
}
