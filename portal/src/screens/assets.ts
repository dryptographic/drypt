import { formatWad, parseWad, shortHex } from "../format";
import {
  amm,
  asset,
  draftBlock,
  fetchNote,
  submitBlock,
  type AssetState,
  type AssetView,
  type MintedNote,
} from "../rpc";
import { custodyValue, setCustodyValue } from "../custody.ts";
import { appendHistory } from "../history.ts";
import { addNote, loadNotes, saveNotes } from "../notes.ts";
import {
  addressOf,
  openedNote,
  randomCounter,
  randomHex,
  sealedOutput,
} from "../sealing.ts";
import {
  copyControl,
  el,
  glossaryNote,
  message,
  nodeProblem,
  problem,
  screenHead,
} from "../ui.ts";
import {
  issuerCommitment,
  signMark,
  signMint,
  signRenounce,
  type DescriptorRequest,
  type WasmWallet,
} from "../wasm.ts";
import {
  assetLink,
  assetScanText,
  downloadMintMark,
  inAppLink,
  mintMarkSvg,
  readMarkFile,
  sealMark,
  type MarkImage,
} from "../mint-mark.ts";
import { subscribeSession, unlockSession, walletSession } from "../session.ts";

const ISSUER_KEY = "drypt.issuers";

/** The native unit, the quote side of every new coin's first pool. */
const NATIVE = "00".repeat(32);
/** The original venue of a pair, matching `drypt-amm`'s default. */
const VENUE_DEFAULT = "00".repeat(32);

/** Canonical pair order: the smaller id first, matching the pool key. */
function canonical(a: string, b: string): { a: string; b: string } {
  return a.toLowerCase() <= b.toLowerCase() ? { a, b } : { a: b, b: a };
}

/** Issuer seeds by issuer commitment. The node never sees them at rest. */
type IssuerStore = Record<string, string>;

function readIssuers(): IssuerStore {
  try {
    const parsed: unknown = JSON.parse(
      custodyValue("issuers") ?? localStorage.getItem(ISSUER_KEY) ?? "{}",
    );
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
    const out: IssuerStore = {};
    for (const [issuer, seed] of Object.entries(parsed)) {
      if (/^[0-9a-f]{64}$/.test(issuer) && typeof seed === "string" && /^[0-9a-f]{64}$/.test(seed)) {
        out[issuer] = seed;
      }
    }
    return out;
  } catch {
    return {};
  }
}

/** Writes the issuer store to custody, or to local storage as a fallback. */
function writeIssuers(raw: string): void {
  if (setCustodyValue("issuers", raw)) return;
  try {
    localStorage.setItem(ISSUER_KEY, raw);
  } catch {
    throw new Error(
      "This browser will not store the issuer key, so the coin could never be renounced. Nothing was minted.",
    );
  }
}

function saveIssuer(issuer: string, seed: string): void {
  writeIssuers(JSON.stringify({ ...readIssuers(), [issuer]: seed }));
}

/**
 * Destroys an issuer seed. Called once the mint is renounced: the authority is
 * burned, so keeping the key would only be a liability.
 */
function forgetIssuer(issuer: string): void {
  const issuers = readIssuers();
  delete issuers[issuer];
  try {
    writeIssuers(JSON.stringify(issuers));
  } catch {
    // The mint is already renounced, so a leftover seed cannot mint.
  }
}

/**
 * The signing seeds this browser holds for an asset's policy, in policy
 * order. A one-key policy is the common case; a multi-key one signs with
 * whatever members are here and lets the node check the threshold.
 */
function seedsFor(entry: AssetView): string[] {
  const issuers = readIssuers();
  return entry.policy
    .map((key) => issuers[key])
    .filter((seed): seed is string => seed !== undefined);
}

/** The pool's opening price, in drypt per whole coin, or an en dash. */
function poolPrice(supply: string, collateral: string, symbol: string): string {
  const whole = /^[1-9][0-9]*$/.test(supply) ? BigInt(supply) : null;
  const backing = parseWad(collateral);
  if (whole === null || backing === null) return "–";
  return `1 ${symbol || "coin"} = ${formatWad(BigInt(backing) / whole)} drypt`;
}

/** Minted against the cap, or the plain total when there is no cap. */
function capLine(entry: AssetView): string {
  return entry.cap === null
    ? `minted ${entry.minted}`
    : `minted ${entry.minted} / ${entry.cap} cap`;
}

/** The descriptor a signing request names: exactly the fields the node holds. */
function descriptorRequest(entry: AssetView): DescriptorRequest {
  return {
    name: entry.name,
    symbol: entry.symbol,
    decimals: entry.decimals,
    policy: entry.policy,
    threshold: entry.threshold,
    ...(entry.cap === null ? {} : { cap: entry.cap }),
    ...(entry.mint_limit === null ? {} : { mint_limit: entry.mint_limit }),
  };
}

const POOLS_KEY = "drypt.pool-positions";

/**
 * The LP position a mint created, by asset id. The pool sandbox keeps shares
 * as a number, not a capability, so this record is the only receipt a minter
 * has: it is written to custody and shown with the mint result.
 */
type PoolPosition = {
  asset: string;
  quote: string;
  shares: string;
  amount_coin: string;
  amount_quote: string;
  at: number;
};

type PoolPositions = Record<string, PoolPosition>;

function readPoolPositions(): PoolPositions {
  try {
    const parsed: unknown = JSON.parse(
      custodyValue("pool-positions") ?? localStorage.getItem(POOLS_KEY) ?? "{}",
    );
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
    const out: PoolPositions = {};
    for (const [id, entry] of Object.entries(parsed)) {
      if (!/^[0-9a-f]{64}$/.test(id) || typeof entry !== "object" || entry === null) continue;
      const value = entry as Record<string, unknown>;
      const decimal = (raw: unknown): raw is string => typeof raw === "string" && /^[0-9]+$/.test(raw);
      if (!decimal(value.shares) || !decimal(value.amount_coin) || !decimal(value.amount_quote)) continue;
      if (typeof value.quote !== "string" || !/^[0-9a-f]{64}$/.test(value.quote)) continue;
      out[id] = {
        asset: id,
        quote: value.quote,
        shares: value.shares,
        amount_coin: value.amount_coin,
        amount_quote: value.amount_quote,
        at: typeof value.at === "number" ? value.at : 0,
      };
    }
    return out;
  } catch {
    return {};
  }
}

function writePoolPositions(raw: string): void {
  if (setCustodyValue("pool-positions", raw)) return;
  localStorage.setItem(POOLS_KEY, raw);
}

function savePoolPosition(position: PoolPosition): void {
  writePoolPositions(JSON.stringify({ ...readPoolPositions(), [position.asset]: position }));
}

function forgetPoolPosition(assetId: string): void {
  const positions = readPoolPositions();
  if (!(assetId in positions)) return;
  delete positions[assetId];
  try {
    writePoolPositions(JSON.stringify(positions));
  } catch {
    // A stale receipt is harmless; the shares still live in the node's pool.
  }
}

const MARKS_KEY = "drypt.pending-marks";

/**
 * Sealed marks awaiting publication, by asset id. A mark is public identity,
 * sealed to a key anyone can derive from the id, so this store holds no
 * secret; it exists only so a failed publication can be retried.
 */
type PendingMarks = Record<string, string>;

function readPendingMarks(): PendingMarks {
  try {
    const parsed: unknown = JSON.parse(
      custodyValue("marks") ?? localStorage.getItem(MARKS_KEY) ?? "{}",
    );
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
    const out: PendingMarks = {};
    for (const [asset, sealed] of Object.entries(parsed)) {
      if (/^[0-9a-f]{64}$/.test(asset) && typeof sealed === "string" && /^([0-9a-f]{2})+$/.test(sealed)) {
        out[asset] = sealed;
      }
    }
    return out;
  } catch {
    return {};
  }
}

function writePendingMarks(raw: string): void {
  if (setCustodyValue("marks", raw)) return;
  localStorage.setItem(MARKS_KEY, raw);
}

/** Best effort: without it the mark can still be published now, only not retried. */
function savePendingMark(asset: string, sealed: string): void {
  try {
    writePendingMarks(JSON.stringify({ ...readPendingMarks(), [asset]: sealed }));
  } catch {
    // Storage is full or blocked; the publication attempt right after decides.
  }
}

function forgetPendingMark(asset: string): void {
  const marks = readPendingMarks();
  if (!(asset in marks)) return;
  delete marks[asset];
  try {
    writePendingMarks(JSON.stringify(marks));
  } catch {
    // A leftover sealed mark is public data and harmless.
  }
}

/** A fresh 32-byte signing seed, generated in the page. */
function newSeed(): string {
  const bytes = new Uint8Array(32);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** 1000000 -> "1,000,000". Prose only: the ledger never sees a comma. */
function group(value: bigint): string {
  return value.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}

/**
 * What a decimal count means, in terms a person can check: the base units in
 * one whole coin, and what that does to the holding they type. Decimals are
 * display metadata; the ledger stores integers.
 */
/** The opening holding in base units: the field counts whole coins. */
function openingUnits(decimals: number, whole: string): bigint {
  return BigInt(whole) * 10n ** BigInt(decimals);
}

function decimalsHelp(decimals: number, supply?: string): string {
  const perCoin = 10n ** BigInt(decimals);
  const coin = decimals === 0 ? "one base unit" : `${group(perCoin)} base units`;
  const whole = supply && /^[0-9]+$/.test(supply) ? BigInt(supply) : null;
  const example =
    whole && whole > 0n ? ` An opening holding of ${group(whole)} is ${group(whole * perCoin)} base units.` : "";
  return `One coin is ${coin}.${example} The ledger stores only integers, and decimals are fixed at mint: they are part of the asset id.`;
}

type Draft = {
  name: string;
  symbol: string;
  decimals: number;
  logo: MarkImage | null;
  gated: boolean;
  supply: string;
  /** Pool collateral in drypt, a WAD decimal string. */
  collateral: string;
};

type Result = {
  view: AssetView;
  mark: boolean;
  warnings: string[];
  pool: PoolPosition | null;
};

export function mountAssets(root: HTMLElement): () => void {
  let step: 1 | 2 | 3 | 4 = 1;
  let draft: Draft = {
    name: "",
    symbol: "",
    decimals: 0,
    logo: null,
    gated: true,
    supply: "1000",
    collateral: "100",
  };
  let result: Result | null = null;
  let registry: AssetState["assets"] = [];
  let busy = false;
  /** The session listener of the step currently mounted, if any. */
  let stepCleanup: (() => void) | null = null;

  const wizardSlot = el("div", { class: "slot", "aria-live": "polite" });
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });
  const controlledSlot = el("div", { class: "slot" });

  const say = (text: string, tone?: "ok" | "error"): void => {
    feedback.textContent = text;
    if (tone) feedback.dataset.tone = tone;
    else delete feedback.dataset.tone;
  };

  function steps(): HTMLElement {
    const labels = ["Name it", "Control it", "Review", "Mint mark"];
    const list = el("ol", { class: "steps" });
    labels.forEach((label, index) => {
      const number = index + 1;
      const state = step === number ? "current" : step > number ? "done" : "todo";
      list.append(
        el(
          "li",
          { class: `step ${state}`, "aria-current": step === number ? "step" : "false" },
          el("span", { class: "step-number" }, String(number)),
          el("span", {}, label),
        ),
      );
    });
    return list;
  }

  function render(): void {
    stepCleanup?.();
    stepCleanup = null;
    wizardSlot.replaceChildren(steps(), stepContent());
    renderPending();
  }

  function stepContent(): HTMLElement {
    if (step === 1) return identityStep();
    if (step === 2) return controlStep();
    if (step === 3) return reviewStep();
    return resultStep();
  }

  function identityStep(): HTMLElement {
    const name = el("input", {
      name: "name",
      value: draft.name,
      placeholder: "drypt",
      maxlength: "48",
      autocomplete: "off",
      "aria-label": "Coin name",
    });
    const symbol = el("input", {
      name: "symbol",
      value: draft.symbol,
      placeholder: "drypt",
      maxlength: "12",
      autocomplete: "off",
      autocapitalize: "none",
      spellcheck: "false",
      "aria-label": "Ticker",
    });
    const decimals = el("select", { name: "decimals", "aria-label": "Decimals" });
    for (const value of [0, 2, 4, 6, 9, 12, 18]) {
      decimals.append(el("option", { value: String(value) }, String(value)));
    }
    decimals.value = String(draft.decimals);
    const decimalsNote = el("p", { class: "card-note" }, decimalsHelp(draft.decimals));
    decimals.addEventListener("change", () => {
      decimalsNote.textContent = decimalsHelp(Number(decimals.value));
    });

    const fileInput = el("input", { type: "file", accept: "image/*", hidden: "" });
    const preview = el(
      "div",
      { class: "mark-preview" },
      draft.logo
        ? el("img", { src: draft.logo.dataUrl, alt: "Your mint mark preview" })
        : el("span", { class: "empty" }, "No mark yet · optional"),
    );
    const choose = el(
      "button",
      { class: "button ghost", type: "button" },
      draft.logo ? "Replace logo" : "Choose a logo",
    );
    choose.addEventListener("click", () => fileInput.click());
    fileInput.addEventListener("change", () => {
      const file = fileInput.files?.[0];
      if (!file) return;
      say("Shrinking your mark…");
      readMarkFile(file)
        .then((image) => {
          // The step re-renders for the preview, so keep what is already typed.
          draft = {
            ...draft,
            name: name.value.trim() || draft.name,
            symbol: symbol.value.trim().toLowerCase() || draft.symbol,
            decimals: Number(decimals.value),
            logo: image,
          };
          say("Mark ready. It is sealed to the coin when you mint.", "ok");
          render();
        })
        .catch((error: unknown) => say(message(error), "error"));
    });

    const next = el("button", { class: "button", type: "button" }, "Continue");
    next.addEventListener("click", () => {
      const nameValue = name.value.trim();
      const symbolValue = symbol.value.trim().toLowerCase();
      if (!nameValue) return say("Give your coin a name.", "error");
      if (!/^[a-z0-9]{1,12}$/.test(symbolValue)) {
        return say("A ticker is 1-12 lowercase letters or digits, like drypt.", "error");
      }
      next.disabled = true;
      say("Checking the registry…");
      void (async () => {
        try {
          const clash = await findClash(nameValue, symbolValue);
          if (clash) {
            return say(
              `"${clash.symbol}" is already registered as ${clash.name}. Pick another name or ticker.`,
              "error",
            );
          }
          draft = {
            ...draft,
            name: nameValue,
            symbol: symbolValue,
            decimals: Number(decimals.value),
          };
          step = 2;
          say("");
          render();
        } catch (error) {
          say(message(error), "error");
        } finally {
          next.disabled = false;
        }
      })();
    });

    return el(
      "section",
      { class: "card form" },
      el("h2", {}, "What are you making?"),
      el(
        "p",
        { class: "card-note" },
        "A name, a ticker and a mark. The ticker is how people spot it in a list; the name is what it means.",
      ),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Name"), name),
        el("label", { class: "field" }, el("span", {}, "Ticker"), symbol),
        el("label", { class: "field" }, el("span", {}, "Decimals"), decimals),
      ),
      decimalsNote,
      el(
        "div",
        { class: "mark-picker" },
        preview,
        el(
          "div",
          {},
          choose,
          fileInput,
          el(
            "p",
            { class: "card-note" },
            "A square image works best. It is encrypted at mint and shown in the center of a scannable mark.",
          ),
        ),
      ),
      el("div", { class: "actions" }, next),
    );
  }

  function controlStep(): HTMLElement {
    const gated = el("input", { type: "radio", name: "gated", value: "yes" });
    const open = el("input", { type: "radio", name: "gated", value: "no" });
    gated.checked = draft.gated;
    open.checked = !draft.gated;
    const supply = el("input", {
      name: "supply",
      value: draft.supply,
      inputmode: "numeric",
      "aria-label": "Initial supply",
    });
    const collateral = el("input", {
      name: "collateral",
      value: draft.collateral,
      inputmode: "decimal",
      "aria-label": "Pool collateral in drypt",
    });
    const supplyNote = el("p", { class: "card-note" }, decimalsHelp(draft.decimals, supply.value));
    const priceLine = el("p", { class: "mint-price", "aria-live": "polite" });
    const paintPrice = (): void => {
      const price = poolPrice(supply.value.trim(), collateral.value, draft.symbol);
      if (price === "–") {
        priceLine.textContent = "Enter an opening holding and collateral to see the pool's opening price.";
        delete priceLine.dataset.tone;
        return;
      }
      priceLine.textContent = `${price} · the pool holds both sides and issues you the shares.`;
      priceLine.dataset.tone = "ok";
    };
    supply.addEventListener("input", () => {
      supplyNote.textContent = decimalsHelp(draft.decimals, supply.value);
      paintPrice();
    });
    collateral.addEventListener("input", paintPrice);
    paintPrice();

    const sessionRow = el("div", { class: "slot" });
    const paintSession = (): void => {
      const session = walletSession();
      if (session?.mode === "full") {
        sessionRow.replaceChildren(
          el(
            "div",
            { class: "notice notice-ok" },
            el("strong", {}, "Wallet unlocked"),
            el("span", {}, `New coins go to ${shortHex(session.address.view_pk)}.`),
          ),
        );
        return;
      }
      const phrase = el("input", {
        name: "phrase",
        type: "password",
        autocomplete: "off",
        placeholder: "recovery phrase",
        "aria-label": "Recovery phrase",
      });
      const unlock = el("button", { class: "button ghost", type: "button" }, "Unlock");
      const form = el("form", {}, phrase);
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        unlock.click();
      });
      unlock.addEventListener("click", () => {
        if (!phrase.value.trim()) return say("Enter your recovery phrase.", "error");
        unlock.disabled = true;
        unlockSession(phrase.value)
          .then((loaded) => {
            if (!loaded) throw new Error("The wallet bundle is unavailable. Build it with `pnpm wasm`.");
            phrase.value = "";
            paintSession();
            say("Wallet unlocked for this session.", "ok");
          })
          .catch((error: unknown) => say(message(error), "error"))
          .finally(() => {
            unlock.disabled = false;
          });
      });
      sessionRow.replaceChildren(
        ...(session?.mode === "watch"
          ? [
              el(
                "div",
                { class: "notice" },
                el("strong", {}, "Watching only"),
                el(
                  "span",
                  {},
                  `This page follows ${shortHex(session.address.view_pk)} with a view key. Minting needs the full wallet.`,
                ),
              ),
            ]
          : []),
        el(
          "div",
          {},
          el(
            "p",
            { class: "card-note" },
            "The coin is minted to your wallet, so unlock it first. The phrase stays in this page.",
          ),
          el(
            "div",
            { class: "form-row" },
            el("label", { class: "field" }, el("span", {}, "Recovery phrase"), form),
          ),
          el("div", { class: "actions" }, unlock),
        ),
      );
    };
    paintSession();
    stepCleanup = subscribeSession(paintSession);

    const back = el("button", { class: "button ghost", type: "button" }, "Back");
    back.addEventListener("click", () => {
      step = 1;
      render();
    });
    const next = el("button", { class: "button", type: "button" }, "Review");
    next.addEventListener("click", () => {
      if (walletSession()?.mode !== "full") {
        return say("Minting needs a full wallet. A watch can read, not mint.", "error");
      }
      if (!/^[1-9][0-9]*$/.test(supply.value.trim())) {
        return say("Your opening holding is a positive whole number of coins.", "error");
      }
      // The ledger stores base units, so the 64-bit bound applies to the
      // converted amount, not to the whole-coin count typed here.
      if (openingUnits(draft.decimals, supply.value.trim()) > 18_446_744_073_709_551_615n) {
        return say("Your opening holding in base units must fit in 64 bits. Lower it or use fewer decimals.", "error");
      }
      const backing = parseWad(collateral.value);
      if (backing === null) {
        return say("Collateral is a drypt amount with up to 18 decimals.", "error");
      }
      if (backing === "0") {
        return say("The pool needs collateral: a mint cannot hand out shares for nothing.", "error");
      }
      if (parseWad(supply.value.trim()) === null) {
        return say("Your opening holding is too large to price against the pool.", "error");
      }
      draft = {
        ...draft,
        gated: gated.checked,
        supply: supply.value.trim(),
        collateral: collateral.value.trim(),
      };
      step = 3;
      say("");
      render();
    });

    return el(
      "section",
      { class: "card form control-card" },
      el(
        "header",
        { class: "control-head" },
        el("p", { class: "eyebrow" }, "step 2 · control"),
        el("h2", {}, "Who can mint it, and what backs it"),
        el(
          "p",
          { class: "card-note" },
          "One authority, one opening holding, one collateral deposit. The pool gets both sides; you get its shares.",
        ),
      ),
      el(
        "fieldset",
        { class: "authority" },
        el("legend", { class: "eyebrow" }, "Mint authority"),
        el(
          "div",
          { class: "authority-grid" },
          el(
            "label",
            { class: "authority-option" },
            gated,
            el(
              "span",
              { class: "authority-body" },
              el(
                "span",
                { class: "authority-title" },
                "This wallet, then burned",
                el("span", { class: "chip" }, "recommended"),
              ),
              el(
                "span",
                { class: "authority-note" },
                "You get the opening holding. At genesis the mint is renounced, so nobody, including you, can create more.",
              ),
            ),
          ),
          el(
            "label",
            { class: "authority-option" },
            open,
            el(
              "span",
              { class: "authority-body" },
              el("span", { class: "authority-title" }, "Nobody · display only"),
              el(
                "span",
                { class: "authority-note" },
                "The name and ticker are registered, but no official mint or mark is possible, and the devnet faucet stays its only source.",
              ),
            ),
          ),
        ),
      ),
      el(
        "div",
        { class: "mint-economics" },
        el("label", { class: "field" }, el("span", {}, "Opening holding · coins"), supply),
        el("label", { class: "field" }, el("span", {}, "Pool collateral · drypt"), collateral),
      ),
      supplyNote,
      priceLine,
      sessionRow,
      el("div", { class: "actions" }, back, next),
    );
  }

  function reviewStep(): HTMLElement {
    // Grouped rows, not an auto-fit grid: at desktop width every value keeps a
    // full line instead of wrapping into a sliver under its label.
    const groupBlock = (title: string, pairs: [string, string][]): HTMLElement =>
      el(
        "div",
        { class: "review-group" },
        el("p", { class: "eyebrow" }, title),
        el(
          "dl",
          { class: "stats review" },
          ...pairs.map(([label, value]) =>
            el("div", { class: "pair" }, el("dt", {}, label), el("dd", {}, value)),
          ),
        ),
      );
    const identity: [string, string][] = [
      ["name", draft.name],
      ["ticker", draft.symbol],
      [
        "decimals",
        draft.decimals === 0
          ? "0 · whole units"
          : `${draft.decimals} · ${group(10n ** BigInt(draft.decimals))} base units per coin`,
      ],
    ];
    const genesis: [string, string][] = [
      [
        "your opening holding",
        `${draft.supply} ${draft.symbol} · ${group(openingUnits(draft.decimals, draft.supply))} base units`,
      ],
      ["pool collateral", `${draft.collateral} drypt`],
      ["pool price", poolPrice(draft.supply, draft.collateral, draft.symbol)],
      ["you receive", `${draft.symbol}/drypt LP shares`],
    ];
    const authority: [string, string][] = [
      ["mint authority", draft.gated ? "burned at genesis" : "none (display only)"],
      [
        "mint mark",
        draft.logo
          ? draft.gated
            ? "sealed at mint"
            : "none: a display-only coin cannot sign a mark"
          : "none",
      ],
    ];
    const back = el("button", { class: "button ghost", type: "button" }, "Back");
    back.addEventListener("click", () => {
      step = 2;
      render();
    });
    const mint = el("button", { class: "button", type: "button" }, "Mint it");
    mint.addEventListener("click", () => void runMint(mint));
    return el(
      "section",
      { class: "card form" },
      el(
        "div",
        { class: "review-head" },
        draft.logo
          ? el("img", { class: "mark-thumb", src: draft.logo.dataUrl, alt: "Your mint mark" })
          : el("div", { class: "mark-thumb empty-mark", "aria-hidden": "true" }),
        el(
          "div",
          {},
          el("h2", {}, "One last look"),
          el(
            "p",
            { class: "card-note" },
            "The id is derived from these fields, so it cannot be renamed later. Minting registers the coin, creates your opening notes, and burns the mint authority.",
          ),
        ),
      ),
      groupBlock("identity", identity),
      groupBlock("genesis", genesis),
      groupBlock("authority", authority),
      el("div", { class: "actions" }, back, mint),
    );
  }

  function resultStep(): HTMLElement {
    const view = result?.view;
    if (!view) return el("section", { class: "card" }, el("p", {}, "Nothing minted yet."));
    const position = result?.pool ?? readPoolPositions()[view.id] ?? null;
    const mark = mintMarkSvg({
      link: assetLink(view.id),
      scan: assetScanText(view.id),
      logo: draft.logo?.dataUrl ?? null,
      label: `Mint mark for ${view.symbol}`,
    });
    const download = el("button", { class: "button ghost", type: "button" }, "Download mark");
    download.addEventListener("click", () => {
      void downloadMintMark(
        { link: assetLink(view.id), scan: assetScanText(view.id), logo: draft.logo?.dataUrl ?? null },
        `${view.symbol}-mint-mark.png`,
      ).then((saved) => say(saved ? "Mark saved." : "This window could not save the mark.", saved ? "ok" : "error"));
    });
    const openMarket = el("button", { class: "button", type: "button" }, "Open in Market");
    openMarket.addEventListener("click", () => {
      location.hash = inAppLink(view.id);
    });
    const openCoin = el("button", { class: "button ghost", type: "button" }, "Coin page");
    openCoin.addEventListener("click", () => {
      location.hash = `#/asset/${view.id}`;
    });
    const again = el("button", { class: "button ghost", type: "button" }, "Create another");
    again.addEventListener("click", () => {
      step = 1;
      result = null;
      draft = {
        name: "",
        symbol: "",
        decimals: 0,
        logo: null,
        gated: true,
        supply: "1000",
        collateral: "100",
      };
      render();
    });
    const warnings = (result?.warnings ?? []).map((warning) =>
      el("p", { class: "feedback", "data-tone": "error" }, warning),
    );
    return el(
      "section",
      { class: "card mark-card" },
      el("p", { class: "eyebrow" }, "Minted"),
      el("h2", {}, `${view.symbol} exists`),
      el(
        "p",
        { class: "card-note" },
        result?.mark
          ? "Scan the mark to read the coin's id: the code is plain text, so any camera can show it."
          : draft.logo
            ? "Your coin is live. The mark could not be published (see below)."
            : "Your coin is live, and its mint is fixed. No mark was chosen.",
      ),
      el("div", { class: "mint-mark" }, mark),
      el(
        "div",
        { class: "mark-meta" },
        el("code", { title: view.id }, assetLink(view.id)),
        copyControl(assetLink(view.id), "Copy the asset link"),
        copyControl(inAppLink(view.id), "Copy the in-app link"),
      ),
      position
        ? el(
            "div",
            { class: "pool-receipt" },
            el("p", { class: "eyebrow" }, "Pool position"),
            el(
              "dl",
              { class: "stats" },
              el("div", { class: "pair" }, el("dt", {}, "pool"), el("dd", {}, `${view.symbol} / drypt`)),
              el("div", { class: "pair" }, el("dt", {}, "shares"), el("dd", {}, formatWad(position.shares))),
              el(
                "div",
                { class: "pair" },
                el("dt", {}, "reserves"),
                el(
                  "dd",
                  {},
                  `${formatWad(position.amount_quote)} drypt · ${formatWad(position.amount_coin)} ${view.symbol}`,
                ),
              ),
            ),
            copyControl(formatWad(position.shares), "Copy the share amount"),
            el(
              "p",
              { class: "card-note" },
              "The shares are the receipt: the devnet pool keeps them by amount, so copy this line before you close the page.",
            ),
          )
        : "",
      el("div", { class: "actions" }, download, openMarket, openCoin, again),
      ...warnings,
    );
  }

  async function runMint(button: HTMLButtonElement): Promise<void> {
    if (busy) return;
    const session = walletSession();
    if (session?.mode !== "full") return say("Unlock a full wallet first.", "error");
    const poolA = parseWad(draft.supply);
    const poolB = parseWad(draft.collateral);
    if (poolA === null || poolB === null || poolB === "0") {
      return say("The pool needs a holding and a collateral amount.", "error");
    }
    busy = true;
    button.disabled = true;
    // One conversion: everything downstream (the signed mint and the faucet)
    // speaks base units, exactly what the ledger stores.
    const units = openingUnits(draft.decimals, draft.supply).toString();
    let created: AssetView | null = null;
    let markPublished = false;
    let noteMinted = false;
    let position: PoolPosition | null = null;
    const warnings: string[] = [];
    try {
      let issuer: string | undefined;
      let seed: string | undefined;
      if (draft.gated) {
        say("Creating your issuer key in this page…");
        seed = newSeed();
        const keys = await issuerCommitment(seed);
        if (!keys) throw new Error("The issuer helper is unavailable. Build the wasm bundle with `pnpm wasm`.");
        issuer = keys.issuer;
        // Store the key before the coin exists. A registered coin whose key
        // was never saved can never be renounced, so its supply stays open.
        saveIssuer(issuer, seed);
      }
      say("Registering the coin…");
      let registered: AssetState;
      try {
        registered = await asset({
          action: "register",
          name: draft.name,
          symbol: draft.symbol,
          decimals: draft.decimals,
          ...(issuer === undefined ? {} : { issuer }),
        });
      } catch (error) {
        if (issuer) forgetIssuer(issuer);
        throw error;
      }
      if (registered.error) {
        if (issuer) forgetIssuer(issuer);
        throw new Error(registered.error);
      }
      created =
        registered.assets.find(
          (entry) =>
            entry.name === draft.name &&
            entry.symbol === draft.symbol &&
            entry.decimals === draft.decimals &&
            (issuer === undefined ? entry.policy.length === 0 : entry.policy.includes(issuer)),
        ) ?? null;
      if (!created) throw new Error("The node accepted the registration but did not return the coin.");

      if (draft.logo && issuer && seed) {
        const coinId = created.id;
        try {
          say("Sealing your mark to the coin…");
          const sealed = await sealMark(coinId, draft.logo.bytes);
          // Keep the sealed mark before anything can fail: it is public
          // identity, and it is what a later retry re-signs.
          savePendingMark(coinId, sealed);
          await publishMark(created, seed, sealed);
          markPublished = true;
        } catch (error) {
          const retry = readPendingMarks()[coinId] ? " Retry it from Unfinished mints." : "";
          warnings.push(`The coin exists, but its mark was not published: ${message(error)}${retry}`);
        }
      }

      say("Seeding the pool with your holding and collateral…");
      position = await seedPool(created, poolA, poolB);
      savePoolPosition(position);

      say(`Minting ${draft.supply} ${draft.symbol} (${group(BigInt(units))} base units)…`);
      if (created.policy.length > 0 && seed) {
        // Every approval this browser can sign, in policy order. The wasm
        // helper re-checks the threshold; checking it first turns a node
        // refusal into a sentence naming what is missing.
        const seeds = seedsFor(created);
        if (seeds.length < created.threshold) {
          throw new Error(
            `This coin needs ${created.threshold} of ${created.policy.length} approvals, and this browser holds ${seeds.length} of its keys. Mint from a browser with more of them.`,
          );
        }
        const minted = await mintIssued(session.wallet, created, seeds, units);
        noteMinted = true;
        if (minted.warning) warnings.push(minted.warning);
        if (readPendingMarks()[created.id]) {
          // The key can still publish the mark, so the mint stays open:
          // renouncing now would burn the only key that can sign it.
          warnings.push(
            `The mint is open until you fix it: publish ${draft.symbol}'s mark or renounce it in Unfinished mints.`,
          );
        } else {
          say(`Fixing ${draft.symbol}'s supply…`);
          await renounce(created, seeds);
        }
      } else {
        const minted = await asset({
          action: "mint",
          asset: created.id,
          amount: units,
          address: session.address,
        });
        if (minted.error) throw new Error(minted.error);
        noteMinted = true;
        if (minted.minted) {
          const warning = trackMinted(minted.minted);
          if (warning) warnings.push(warning);
        }
      }

      result = { view: created, mark: markPublished, warnings, pool: position };
      step = 4;
      // The activity ledger gets the mint as a receipt: Home and the Wallet read
      // it from custody, so the coin stays visible after the page closes.
      try {
        appendHistory({
          kind: "mint",
          at: Date.now(),
          asset: created.id,
          amount: units,
        });
      } catch (error) {
        warnings.push(`The mint could not be recorded in activity: ${message(error)}`);
      }
      say(
        position ? `Minted. ${formatWad(position.shares)} pool shares are yours.` : "Minted. Your mark is ready.",
        "ok",
      );
      void loadRegistry();
    } catch (error) {
      if (created) {
        if (position && !noteMinted) {
          // No note was minted, so the pool deposit is the only record of a
          // holding that never existed: undo it rather than leave phantom shares.
          try {
            await amm({ action: "reset", asset_a: created.id, asset_b: NATIVE });
            forgetPoolPosition(created.id);
            position = null;
          } catch {
            // The receipt still names the shares; keep it rather than lose it.
          }
        }
        // The mark may already be published: the failure is the step after it.
        result = { view: created, mark: markPublished, warnings: [...warnings, message(error)], pool: position };
        step = 4;
        say("The coin exists, but the last step failed.", "error");
        void loadRegistry();
      } else {
        say(message(error), "error");
      }
    } finally {
      busy = false;
      button.disabled = false;
      render();
    }
  }

  /**
   * Deposits the opening holding and its collateral into the coin's first
   * pool, and returns the LP position. The pool sandbox keeps the two sides;
   * the shares are the minter's receipt.
   */
  async function seedPool(
    entry: AssetView,
    amountCoin: string,
    amountCollateral: string,
  ): Promise<PoolPosition> {
    const pair = canonical(entry.id, NATIVE);
    const coinFirst = pair.a === entry.id;
    const state = await amm({
      action: "add",
      asset_a: pair.a,
      asset_b: pair.b,
      amount_a: coinFirst ? amountCoin : amountCollateral,
      amount_b: coinFirst ? amountCollateral : amountCoin,
    });
    if (state.error) throw new Error(state.error);
    const pool =
      state.pools.find(
        (candidate) =>
          candidate.pair.a === pair.a && candidate.pair.b === pair.b && candidate.venue === VENUE_DEFAULT,
      ) ?? state.pools.find((candidate) => candidate.pair.a === pair.a && candidate.pair.b === pair.b);
    if (!pool) throw new Error("The node accepted the deposit but returned no pool.");
    if (pool.pool.shares === "0") throw new Error("The pool issued no shares: the deposit was empty.");
    return {
      asset: entry.id,
      quote: NATIVE,
      shares: pool.pool.shares,
      amount_coin: coinFirst ? pool.pool.a : pool.pool.b,
      amount_quote: coinFirst ? pool.pool.b : pool.pool.a,
      at: Date.now(),
    };
  }

  /** Seals one note, signs the mint in the page, and submits the block. */
  async function mintIssued(
    wallet: WasmWallet,
    entry: AssetView,
    seeds: string[],
    raw: string,
  ): Promise<{ note: MintedNote; warning: string | null }> {
    if (entry.policy.length === 0) throw new Error("This coin has no issuance policy.");
    const sealed = sealedOutput(
      wallet.seal_note(
        JSON.stringify({
          address: addressOf(wallet.address()),
          counter: randomCounter(),
          amount: raw,
          rho: randomHex(32),
          asset: entry.id,
        }),
      ),
    );
    const opened = openedNote(
      wallet.open_note(JSON.stringify({ envelope: sealed.envelope, payload: sealed.payload })),
    );
    if (opened.commitment !== sealed.commitment) {
      throw new Error("The sealed note does not open to the commitment it was minted at.");
    }
    const signed = await signMint({
      seeds,
      descriptor: descriptorRequest(entry),
      amount: raw,
      commitment: sealed.commitment,
    });
    if (!signed) throw new Error("The signing helper is unavailable. Build the wasm bundle with `pnpm wasm`.");
    if (signed.asset !== entry.id) throw new Error("The signed record does not name this coin.");
    const note: MintedNote = {
      asset: entry.id,
      amount: raw,
      commitment: sealed.commitment,
      envelope: sealed.envelope,
      payload: sealed.payload,
    };
    const draft = await draftBlock([sealed.commitment], [], [signed.mint]);
    await submitBlock(draft.block);
    // The block is accepted, so the note is real: keep it before any
    // read-back check, or a node slow to index would cost the minted funds.
    const warning = trackMinted(note);
    if (!(await fetchNote(sealed.commitment))) {
      return {
        note,
        warning:
          warning ??
          "The node accepted the block but does not index the minted note yet. The note is in your wallet; the receipt is in Market.",
      };
    }
    return { note, warning };
  }

  /**
   * Ends the mint for good: signs the renunciation, carries it in a block,
   * and destroys the issuer seed. Once this returns, no key, here or anywhere,
   * can raise the supply.
   */
  async function renounce(entry: AssetView, seeds: string[]): Promise<void> {
    if (entry.policy.length === 0) throw new Error("This coin has no issuance policy.");
    const signed = await signRenounce({ seeds, descriptor: descriptorRequest(entry) });
    if (!signed) throw new Error("The signing helper is unavailable. Build the wasm bundle with `pnpm wasm`.");
    if (signed.asset !== entry.id) throw new Error("The signed record does not name this coin.");
    const state = await asset({ action: "renounce", asset: entry.id, renounce: signed.renounce });
    if (state.error) throw new Error(state.error);
    for (const key of entry.policy) forgetIssuer(key);
    // The key is gone, so the mark can never be signed again.
    forgetPendingMark(entry.id);
  }

  /** Keeps a minted note in wallet custody; returns why it could not. */
  function trackMinted(note: MintedNote): string | null {
    try {
      saveNotes(
        addNote(loadNotes(), {
          commitment: note.commitment,
          sealed: { envelope: note.envelope, payload: note.payload },
        }),
      );
      return null;
    } catch (error) {
      return `The minted note could not be saved to custody: ${message(error)}. Copy the receipt from Market before closing this page.`;
    }
  }

  /** Re-signs a sealed mark and carries it to the node. */
  async function publishMark(entry: AssetView, seed: string, sealed: string): Promise<void> {
    const signed = await signMark({ seed, asset: entry.id, sealed });
    if (!signed) throw new Error("The signing helper is unavailable. Build the wasm bundle with `pnpm wasm`.");
    const marked = await asset({
      action: "mark",
      asset: entry.id,
      sealed,
      issuer_key: signed.issuer_key,
      signature: signed.signature,
    });
    if (marked.error) throw new Error(marked.error);
    forgetPendingMark(entry.id);
  }

  /**
   * Coins whose mint stayed open: their seed is still here and the node has
   * not seen a renunciation. Finishing is the only action; never a mint.
   */
  function renderPending(): void {
    const open = registry.filter((entry) => seedsFor(entry).length > 0 && !entry.renounced);
    if (open.length === 0) {
      controlledSlot.replaceChildren();
      return;
    }
    const marks = readPendingMarks();
    const rows = open.map((entry) => {
      const fix = el("button", { class: "button ghost", type: "button" }, `Fix ${entry.symbol}'s supply`);
      fix.addEventListener("click", () => {
        fix.disabled = true;
        say(`Renouncing ${entry.symbol}'s mint…`);
        renounce(entry, seedsFor(entry))
          .then(() => {
            say(`${entry.symbol}'s supply is fixed and its key is gone.`, "ok");
            void loadRegistry();
          })
          .catch((error: unknown) => say(message(error), "error"))
          .finally(() => {
            fix.disabled = false;
          });
      });
      const sealed = marks[entry.id];
      let mark: HTMLButtonElement | null = null;
      if (sealed !== undefined) {
        const button = el("button", { class: "button ghost", type: "button" }, `Publish ${entry.symbol}'s mark`);
        button.addEventListener("click", () => {
          button.disabled = true;
          say(`Publishing ${entry.symbol}'s mark…`);
          publishMark(entry, seedsFor(entry)[0], sealed)
            .then(() => {
              say(`${entry.symbol}'s mark is published.`, "ok");
              void loadRegistry();
            })
            .catch((error: unknown) => say(message(error), "error"))
            .finally(() => {
              button.disabled = false;
            });
        });
        mark = button;
      }
      return el(
        "li",
        { class: "controlled-row" },
        el("span", { class: "asset-symbol" }, entry.symbol),
        el("span", { class: "asset-name" }, entry.name),
        el("span", { class: "grow" }),
        el("span", { class: "asset-minted" }, capLine(entry)),
        ...(entry.policy.length > 1
          ? [el("span", { class: "asset-policy" }, `${entry.threshold} of ${entry.policy.length} keys`)]
          : []),
        ...(mark ? [mark] : []),
        fix,
      );
    });
    controlledSlot.replaceChildren(
      el(
        "section",
        { class: "card" },
        el("h2", {}, "Unfinished mints"),
        el(
          "p",
          { class: "card-note" },
          "These coins were registered here but their mint was not finished. Fixing the supply burns the mint authority for good; a mark can only be published while its key is still here.",
        ),
        el("ul", { class: "asset-list" }, ...rows),
      ),
    );
  }

  async function loadRegistry(): Promise<void> {
    try {
      registry = (await asset({ action: "status" })).assets;
      renderPending();
    } catch (error) {
      registry = [];
      controlledSlot.replaceChildren(
        problem("Registry unreachable", nodeProblem(error), () => void loadRegistry()),
      );
    }
  }

  /**
   * The registry entry that already uses this name or ticker, ignoring case.
   * Fetches the registry when it has not loaded, so the check is never skipped.
   */
  async function findClash(name: string, symbol: string): Promise<AssetView | null> {
    let entries = registry;
    if (entries.length === 0) {
      entries = (await asset({ action: "status" })).assets;
      registry = entries;
    }
    const wantedName = name.toLowerCase();
    const wantedSymbol = symbol.toLowerCase();
    return (
      entries.find(
        (entry) =>
          entry.symbol.toLowerCase() === wantedSymbol || entry.name.toLowerCase() === wantedName,
      ) ?? null
    );
  }

  render();
  void loadRegistry();
  root.append(
    screenHead(
      "Create",
      "Mint your own coin",
      glossaryNote(
        "Four short steps: name it, choose who can mint it, review, and get a scannable mark. Your keys stay in this browser.",
        ["asset", "issuer", "note"],
      ),
    ),
    el("section", { class: "card wizard" }, wizardSlot, feedback),
    controlledSlot,
  );
  return () => {
    stepCleanup?.();
  };
}
