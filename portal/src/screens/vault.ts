import { formatPercent, formatWad, parseWad } from "../format";
import { vault, type VaultAction, type VaultState } from "../rpc";
import { arm, el, glossaryNote, message, nodeProblem, problem, screenHead, spinner } from "../ui";

/**
 * The Stable screen is the stability pool, not a lending desk: a deposit of
 * the unit earns the collateral seized from a position that falls under its
 * minimum, pro rata. The engine's borrowing actions exist in `drypt-stable`,
 * but they are deliberately not exposed here: drypt is a money substrate, not
 * a loan product.
 */

type Control = {
  label: string;
  group: "pool" | "risk";
  kind?: "primary" | "danger";
  /** Present when the action is irreversible: the second click runs it. */
  confirm?: string;
  build: (amount: string) => VaultAction | string;
};

function group(label: string, row: HTMLElement): HTMLElement {
  return el("div", { class: "action-group" }, el("p", { class: "action-label" }, label), row);
}

function amountPayload(raw: string): string | null {
  return parseWad(raw);
}

export function mountVault(root: HTMLElement): () => void {
  const stateSlot = el("div", { class: "slot", "aria-live": "polite" });
  const amount = el("input", { name: "amount", value: "100", inputmode: "decimal", "aria-label": "Amount" });
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });
  const actions = el("div", { class: "actions" });

  const controls: Control[] = [
    {
      label: "Deposit into the pool",
      group: "pool",
      kind: "primary",
      build: (rawAmount) => {
        const parsed = amountPayload(rawAmount);
        return parsed === null ? "Amount is a decimal like 100 or 12.5." : { action: "stability", amount: parsed };
      },
    },
    { label: "Claim collateral", group: "pool", build: () => ({ action: "claim" }) },
    {
      label: "Withdraw from the pool",
      group: "pool",
      build: (rawAmount) => {
        const parsed = amountPayload(rawAmount);
        return parsed === null ? "Amount is a decimal like 100 or 12.5." : { action: "unstake", amount: parsed };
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
    pool: el("div", { class: "actions" }),
    risk: el("div", { class: "actions" }),
  };
  actions.append(group("Stability pool · earn", rows.pool), group("Risky · ask twice", rows.risk));

  const buttons = controls.map((control) => {
    const kind = control.kind === "primary" ? "" : control.kind === "danger" ? " danger" : " ghost";
    const button = el("button", { class: `button${kind}`, type: "button" }, control.label);
    const act = (): void => {
      const payload = control.build(amount.value);
      if (typeof payload === "string") {
        feedback.textContent = payload;
        feedback.dataset.tone = "error";
        return;
      }
      void run(payload);
    };
    const valid = (): boolean => typeof control.build(amount.value) !== "string";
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
      "The stability pool",
      glossaryNote(
        "The unit aims to hold its peg; the pool is what absorbs a position that falls under. Deposit the unit to earn the collateral seized at liquidation, pro rata, then claim or withdraw whenever you like.",
        ["stable unit", "stability pool"],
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
        "A live sandbox: every button runs the real stability pool on your node. No real money moves.",
      ),
      el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Amount"), amount)),
      actions,
      feedback,
    ),
  );

  void load();
  return () => undefined;
}

/** The pool share as a WAD fraction of the pool, or null without a deposit. */
function shareWad(state: VaultState): string | null {
  if (!state.pool_share) return null;
  const pool = BigInt(state.pool.stable);
  if (pool === 0n) return null;
  return ((BigInt(state.pool_share.stable) * 10n ** 18n) / pool).toString();
}

/** Where the unit price came from, in words the reader can act on. */
function priceSource(source: VaultState["price_source"]): string {
  return source.kind === "caller"
    ? "caller-supplied, unproven"
    : `quorum median of ${source.feeders} feeders`;
}

function stateView(state: VaultState): HTMLElement {
  const share = shareWad(state);
  const fill = share === null ? 0 : Math.min((Number(BigInt(share)) / 1e18) * 100, 100);
  const tone = share === null ? "idle" : "ok";
  const label = share === null ? "no deposit" : `your share ${formatPercent(share)}`;

  const gauge = el(
    "div",
    { class: "gauge", "aria-hidden": "true" },
    el("div", { class: `gauge-fill ${tone}`, style: `width:${fill}%` }),
  );

  const stats = el("dl", { class: "stats" });
  const pairs: Array<[string, string]> = [
    ["pool collateral", formatWad(state.pool.collateral)],
    ["your unit", state.pool_share ? formatWad(state.pool_share.stable) : "0"],
    ["your collateral", state.pool_share ? formatWad(state.pool_share.collateral) : "0"],
    ["unit outstanding", formatWad(state.total_debt)],
    ["unit price", `$${formatWad(state.price)}`],
    ["price source", priceSource(state.price_source)],
  ];
  for (const [name, value] of pairs) {
    stats.append(el("div", { class: "pair" }, el("dt", {}, name), el("dd", {}, value)));
  }

  const stranded =
    state.vault === null
      ? ""
      : "This sandbox still holds a collateral position opened earlier: reset it to clear the books.";

  return el(
    "article",
    { class: "card vault-card" },
    el(
      "header",
      { class: "vault-head" },
      el(
        "div",
        {},
        el("p", { class: "eyebrow" }, "Stability pool · unit"),
        el("p", { class: "hero-number" }, formatWad(state.pool.stable)),
      ),
      el("span", { class: `chip ${tone}` }, label),
    ),
    gauge,
    el(
      "p",
      { class: "gauge-legend" },
      "a share is pro rata: seized collateral divides by deposit, not by identity.",
    ),
    stats,
    stranded ? el("p", { class: "card-note" }, stranded) : "",
  );
}
