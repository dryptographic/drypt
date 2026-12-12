import { shortHex } from "../format";
import {
  asset,
  draftBlock,
  fetchAssets,
  fetchNote,
  submitBlock,
  type AssetState,
  type MintedNote,
} from "../rpc";
import { custodyValue, setCustodyValue } from "../custody.ts";
import { addNote, loadNotes, saveNotes } from "../notes.ts";
import { addressOf, openedNote, randomCounter, randomHex, sealedOutput } from "../sealing.ts";
import { el, glossaryNote, message, nodeProblem, problem, screenHead, spinner } from "../ui";
import { issuerCommitment, loadWasmWallet, signMint, type WasmWallet } from "../wasm";

const STORE_KEY = "drypt.minted";
const ISSUER_KEY = "drypt.issuers";
const NATIVE = "00".repeat(32);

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

function saveIssuer(issuer: string, seed: string): void {
  const raw = JSON.stringify({ ...readIssuers(), [issuer]: seed });
  if (!setCustodyValue("issuers", raw)) localStorage.setItem(ISSUER_KEY, raw);
}

/** A fresh 32-byte signing seed, generated in the page. */
function newSeed(): string {
  const bytes = new Uint8Array(32);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

type TrackedMint = {
  asset: string;
  symbol: string;
  amount: string;
  commitment: string;
  envelope: { view_ct: string; spend_ct: string; counter: number };
  payload: string;
};

type Registry = AssetState["assets"];

export function mountAssets(root: HTMLElement): () => void {
  const registrySlot = el("div", { class: "slot", "aria-live": "polite" });
  let registry: Registry = [];

  const phrase = el("input", {
    name: "phrase",
    type: "password",
    spellcheck: "false",
    autocomplete: "off",
    placeholder: "recovery phrase",
    "aria-label": "Recovery phrase",
  });
  const assetSelect = el("select", { name: "asset", "aria-label": "Asset" });
  const amount = el("input", {
    name: "amount",
    value: "100",
    inputmode: "numeric",
    "aria-label": "Amount in base units",
  });
  const mintButton = el("button", { class: "button", type: "button" }, "Mint to my address");
  // Keep the phrase in a form (password-manager pairing, Enter submits) while
  // the mint button stays the one path that runs.
  const phraseForm = el("form", {}, phrase);
  phraseForm.addEventListener("submit", (event) => {
    event.preventDefault();
    mintButton.click();
  });
  const mintFeedback = el("p", { class: "feedback", "aria-live": "polite" });
  const receipt = el("div", { class: "slot", "aria-live": "polite" });
  const issuerSeed = el("input", {
    name: "issuer-seed",
    spellcheck: "false",
    autocomplete: "off",
    placeholder: "32-byte hex seed",
    "aria-label": "Issuer seed",
  });
  const issuerSeedLabel = el("span", {}, "Issuer seed");
  const issuerSeedField = el("label", { class: "field" }, issuerSeedLabel, issuerSeed);
  issuerSeedField.hidden = true;

  const name = el("input", { name: "name", placeholder: "Solar", "aria-label": "Asset name" });
  const symbol = el("input", { name: "symbol", placeholder: "SOLR", "aria-label": "Asset symbol" });
  const decimals = el("input", {
    name: "decimals",
    value: "0",
    inputmode: "numeric",
    "aria-label": "Display decimals",
  });
  const registerButton = el("button", { class: "button ghost", type: "button" }, "Register asset");
  const registerFeedback = el("p", { class: "feedback", "aria-live": "polite" });
  const issuerGated = el("input", { name: "issuer-gated", type: "checkbox" });
  issuerGated.checked = true;
  const issuerNotice = el("div", { class: "slot", "aria-live": "polite" });

  const holdingsSlot = el("div", { class: "slot" });
  let tracked = readTracked();

  function persist(): void {
    const raw = JSON.stringify(tracked);
    if (!setCustodyValue("minted", raw)) localStorage.setItem(STORE_KEY, raw);
  }

  function track(note: MintedNote, symbol: string): void {
    if (tracked.some((entry) => entry.commitment === note.commitment)) return;
    tracked = [
      ...tracked,
      {
        asset: note.asset,
        symbol,
        amount: note.amount,
        commitment: note.commitment,
        envelope: note.envelope,
        payload: note.payload,
      },
    ];
    persist();
    renderHoldings();
  }

  function applyRegistry(list: Registry): void {
    registry = list;
    registrySlot.replaceChildren(registryView(registry));
    renderSelect();
  }

  function apply(state: AssetState): void {
    applyRegistry(state.assets);
  }

  function renderSelect(): void {
    const previous = assetSelect.value;
    assetSelect.replaceChildren();
    for (const entry of registry) {
      assetSelect.append(
        el("option", { value: entry.id === NATIVE ? "native" : entry.id }, `${entry.symbol} · ${entry.name}`),
      );
    }
    if (registry.some((entry) => (entry.id === NATIVE ? "native" : entry.id) === previous)) {
      assetSelect.value = previous;
    }
    renderIssuerField();
  }

  /** The registry entry behind the asset picker, if any. */
  function selectedEntry(): Registry[number] | null {
    const value = assetSelect.value;
    return registry.find((candidate) => (candidate.id === NATIVE ? "native" : candidate.id) === value) ?? null;
  }

  /** The issuer commitment of the selected asset, if it has one. */
  function selectedIssuer(): string | null {
    return selectedEntry()?.issuer ?? null;
  }

  /** An issued asset needs its seed to mint: offer the one this browser holds. */
  function renderIssuerField(): void {
    const issuer = selectedIssuer();
    issuerSeedField.hidden = issuer === null;
    if (issuer === null) {
      issuerSeed.value = "";
      return;
    }
    const held = readIssuers()[issuer];
    issuerSeed.value = held ?? "";
    issuerSeedLabel.textContent = held ? "Issuer seed · held" : "Issuer seed";
  }

  function renderHoldings(): void {
    const totals = new Map<string, bigint>();
    for (const entry of tracked) {
      totals.set(entry.symbol, (totals.get(entry.symbol) ?? 0n) + BigInt(entry.amount));
    }

    const summary = el("dl", { class: "stats" });
    if (totals.size === 0) {
      summary.append(el("div", { class: "pair" }, el("dt", {}, "notes"), el("dd", {}, "none")));
    } else {
      for (const [ticker, total] of totals) {
        summary.append(
          el("div", { class: "pair" }, el("dt", {}, ticker), el("dd", {}, total.toString())),
        );
      }
    }

    const list = el("ul", { class: "notes" });
    if (tracked.length === 0) {
      list.append(el("li", {}, el("div", { class: "empty" }, "No minted notes in this browser yet.")));
    }
    for (const entry of tracked) {
      const remove = el(
        "button",
        { class: "copy", type: "button", "aria-label": `Forget ${shortHex(entry.commitment)}` },
        "remove",
      );
      remove.addEventListener("click", () => {
        tracked = tracked.filter((candidate) => candidate.commitment !== entry.commitment);
        persist();
        renderHoldings();
      });
      list.append(
        el(
          "li",
          { class: "note-row" },
          el("span", { class: "asset-symbol" }, entry.symbol),
          el("code", { title: entry.commitment }, shortHex(entry.commitment)),
          el("span", { class: "grow" }),
          el("span", { class: "note-status" }, entry.amount),
          remove,
        ),
      );
    }

    holdingsSlot.replaceChildren(
      el(
        "section",
        { class: "card" },
        el("h2", {}, "Holdings"),
        el("p", { class: "card-note" }, "Sealed notes this browser minted. Kept locally, never uploaded."),
        summary,
        list,
      ),
    );
  }

  assetSelect.addEventListener("change", renderIssuerField);

  mintButton.addEventListener("click", () => {
    void mint();
  });

  async function mint(): Promise<void> {
    const raw = amount.value.trim();
    if (!/^(0|[1-9][0-9]*)$/.test(raw) || raw === "0") {
      mintFeedback.textContent = "Amount is a positive whole number of base units.";
      mintFeedback.dataset.tone = "error";
      return;
    }
    if (!phrase.value.trim()) {
      mintFeedback.textContent = "Enter the recovery phrase that should receive the note.";
      mintFeedback.dataset.tone = "error";
      return;
    }
    mintButton.disabled = true;
    receipt.replaceChildren();
    mintFeedback.textContent = "Deriving your address…";
    delete mintFeedback.dataset.tone;
    try {
      const wallet = await loadWasmWallet(phrase.value.trim());
      if (!wallet) {
        throw new Error("The wallet bundle is unavailable. Build it with `pnpm wasm`.");
      }
      const issuer = selectedIssuer();
      if (issuer === null) {
        await mintFaucet(wallet, raw);
      } else {
        await mintIssued(wallet, issuer, raw);
      }
    } catch (error) {
      mintFeedback.textContent = message(error);
      mintFeedback.dataset.tone = "error";
    } finally {
      mintButton.disabled = false;
    }
  }

  /** The native unit: a devnet faucet whose total the node journals. */
  async function mintFaucet(wallet: WasmWallet, raw: string): Promise<void> {
    mintFeedback.textContent = "Minting…";
    const state = await asset({
      action: "mint",
      asset: assetSelect.value || "native",
      amount: raw,
      address: addressOf(wallet.address()),
    });
    apply(state);
    if (state.error) throw new Error(state.error);
    if (!state.minted) throw new Error("The node minted nothing.");
    const opened = openMinted(wallet, state.minted);
    const ticker = symbolOf(registry, state.minted.asset);
    track(state.minted, ticker);
    receipt.append(receiptView(state.minted, ticker, opened.amount));
    mintFeedback.textContent = `Minted ${opened.amount} ${ticker} · opened and matched by your wallet${custodyNote(state.minted)}`;
    mintFeedback.dataset.tone = "ok";
    phrase.value = "";
  }

  /**
   * An issued asset: the note is sealed and the mint record is signed in this
   * page, then the node only drafts and submits the block. The issuer seed
   * never reaches the node.
   */
  async function mintIssued(wallet: WasmWallet, issuer: string, raw: string): Promise<void> {
    const entry = selectedEntry();
    if (!entry) throw new Error("The selected asset is not in the registry.");
    const seed = issuerSeed.value.trim();
    if (!/^[0-9a-f]{64}$/.test(seed)) {
      throw new Error(
        "This asset is issuer-gated: paste its 32-byte issuer seed (the browser that registered it holds one).",
      );
    }
    mintFeedback.textContent = "Sealing the note…";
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
    mintFeedback.textContent = "Signing the mint in this page…";
    const signed = await signMint({
      seed,
      descriptor: { name: entry.name, symbol: entry.symbol, decimals: entry.decimals, issuer },
      amount: raw,
      commitment: sealed.commitment,
    });
    if (!signed) {
      throw new Error("The signing helper is unavailable. Build the wasm bundle with `pnpm wasm`.");
    }
    if (signed.asset !== entry.id) {
      throw new Error("The signed record does not name the selected asset.");
    }
    const note: MintedNote = {
      asset: entry.id,
      amount: raw,
      commitment: sealed.commitment,
      envelope: sealed.envelope,
      payload: sealed.payload,
    };
    // Open the note before publishing: a sealed note the wallet cannot read
    // must never reach the chain as an untracked mint.
    const opened = openMinted(wallet, note);
    mintFeedback.textContent = "Drafting the block…";
    const draft = await draftBlock([sealed.commitment], [], [signed.mint]);
    mintFeedback.textContent = "Submitting…";
    const blockId = await submitBlock(draft.block);
    if (!(await fetchNote(sealed.commitment))) {
      throw new Error("The node accepted the block but does not index the minted note.");
    }
    const ticker = symbolOf(registry, note.asset);
    track(note, ticker);
    receipt.append(receiptView(note, ticker, opened.amount));
    mintFeedback.textContent = `Minted ${opened.amount} ${ticker} · signed in this page · block ${shortHex(blockId)}${custodyNote(note)}`;
    mintFeedback.dataset.tone = "ok";
    phrase.value = "";
    void load();
  }

  registerButton.addEventListener("click", () => {
    void register();
  });

  async function register(): Promise<void> {
    const parsed = Number(decimals.value.trim());
    if (!name.value.trim() || !/^[A-Za-z0-9]{1,12}$/.test(symbol.value.trim())) {
      registerFeedback.textContent = "A name and a 1-12 character ASCII ticker are required.";
      registerFeedback.dataset.tone = "error";
      return;
    }
    if (!Number.isInteger(parsed) || parsed < 0 || parsed > 18) {
      registerFeedback.textContent = "Decimals are an integer from 0 to 18.";
      registerFeedback.dataset.tone = "error";
      return;
    }
    registerButton.disabled = true;
    registerFeedback.textContent = "Registering…";
    delete registerFeedback.dataset.tone;
    issuerNotice.replaceChildren();
    try {
      // An issuer-gated asset gets a fresh key in this page: the node stores
      // only the commitment, and the seed stays in this browser.
      let issuer: string | undefined;
      let seed: string | undefined;
      if (issuerGated.checked) {
        seed = newSeed();
        const keys = await issuerCommitment(seed);
        if (!keys) {
          throw new Error("The issuer helper is unavailable. Build the wasm bundle with `pnpm wasm`.");
        }
        issuer = keys.issuer;
      }
      const state = await asset({
        action: "register",
        name: name.value.trim(),
        symbol: symbol.value.trim(),
        decimals: parsed,
        ...(issuer === undefined ? {} : { issuer }),
      });
      apply(state);
      if (state.error) throw new Error(state.error);
      if (issuer !== undefined && seed !== undefined) {
        saveIssuer(issuer, seed);
        issuerNotice.replaceChildren(
          el(
            "div",
            { class: "notice notice-ok" },
            el("strong", {}, "Issuer key"),
            el("span", {}, "The only key that can mint this asset. It is kept in this browser: back up the seed."),
            el("code", {}, seed),
          ),
        );
      }
      registerFeedback.textContent = state.event ?? "Registered.";
      registerFeedback.dataset.tone = "ok";
      name.value = "";
      symbol.value = "";
    } catch (error) {
      registerFeedback.textContent = message(error);
      registerFeedback.dataset.tone = "error";
    } finally {
      registerButton.disabled = false;
    }
  }

  async function load(): Promise<void> {
    registrySlot.replaceChildren(spinner("Reading the registry…"));
    try {
      applyRegistry(await fetchAssets());
    } catch (error) {
      registrySlot.replaceChildren(problem("Registry unreachable", nodeProblem(error), () => void load()));
    }
  }

  root.append(
    screenHead(
      "Assets",
      "The minted ecosystem",
      glossaryNote(
        "Every asset is an id anyone can recompute. Notes carry that id sealed, so ownership stays private.",
        ["asset", "issuer", "note"],
      ),
    ),
    registrySlot,
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Mint"),
      el(
        "p",
        { class: "card-note" },
        "Seals a real note to your phrase's address. The native unit is a devnet faucet; an issued asset is signed here, so the node never sees the issuer seed.",
      ),
      el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Recovery phrase"), phraseForm)),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Asset"), assetSelect),
        el("label", { class: "field" }, el("span", {}, "Amount"), amount),
        issuerSeedField,
      ),
      el("div", { class: "actions" }, mintButton),
      mintFeedback,
      receipt,
    ),
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Register"),
      el("p", { class: "card-note" }, "The id is derived from the descriptor; it cannot be renamed later."),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Name"), name),
        el("label", { class: "field" }, el("span", {}, "Ticker"), symbol),
        el("label", { class: "field" }, el("span", {}, "Decimals"), decimals),
        el("label", { class: "field field-check" }, issuerGated, el("span", {}, "Issuer-gated")),
      ),
      el("div", { class: "actions" }, registerButton),
      registerFeedback,
      issuerNotice,
    ),
    holdingsSlot,
  );

  renderHoldings();
  void load();
  return () => undefined;
}

function registryView(registry: Registry): HTMLElement {
  const rows = registry.map((entry) =>
    el(
      "li",
      { class: "asset-row" },
      el("span", { class: "asset-symbol" }, entry.symbol),
      el("span", { class: "asset-name" }, entry.name),
      el("code", { title: entry.id }, shortHex(entry.id)),
      el("span", { class: "asset-minted" }, `minted ${entry.minted}`),
      entry.id === NATIVE
        ? el("span", { class: "chip ok" }, "native")
        : entry.issuer
          ? el("span", { class: "chip ok" }, "issued")
          : el("span", { class: "chip idle" }, `${entry.decimals} dp`),
    ),
  );
  return el(
    "section",
    { class: "card asset-card" },
    el("h2", {}, `Registry · ${registry.length}`),
    el("p", { class: "card-note" }, "Ordered by id. The native unit is always first."),
    el("ul", { class: "asset-list" }, ...rows),
  );
}

function receiptView(note: MintedNote, symbol: string, opened: string): HTMLElement {
  const stats = el("dl", { class: "stats" });
  for (const [label, value] of [
    ["asset", symbol],
    ["opened", opened],
    ["envelope", `counter ${note.envelope.counter}`],
    ["commitment", shortHex(note.commitment)],
  ]) {
    stats.append(el("div", { class: "pair" }, el("dt", {}, label), el("dd", {}, value)));
  }
  return el(
    "div",
    { class: "notice notice-ok" },
    el("strong", {}, "Sealed note"),
    el("span", {}, "The node published the commitment; only your wallet can open it."),
    stats,
  );
}

function symbolOf(registry: Registry, id: string): string {
  return registry.find((entry) => entry.id === id)?.symbol ?? shortHex(id);
}

/**
 * Hands a minted note to the wallet's custody store, so the Wallet screen can
 * spend it. Returns a suffix for the feedback line: silence on success, a
 * warning when the funds are on chain but this browser could not keep them.
 */
function custodyNote(note: MintedNote): string {
  try {
    saveNotes(
      addNote(loadNotes(), {
        commitment: note.commitment,
        sealed: { envelope: note.envelope, payload: note.payload },
      }),
    );
    return " · held by your wallet";
  } catch {
    return " · warning: custody write failed, copy the sealed note from the receipt now";
  }
}

/** Opens a minted note with the wallet that sealed it and checks it is ours. */
function openMinted(wallet: WasmWallet, note: MintedNote): { amount: string; commitment: string } {
  const opened = openedNote(
    wallet.open_note(JSON.stringify({ envelope: note.envelope, payload: note.payload })),
  );
  if (opened.commitment !== note.commitment) {
    throw new Error("The sealed note does not open to the commitment it was minted at.");
  }
  return { amount: opened.amount, commitment: opened.commitment };
}

/** Local metadata only: a malformed entry is dropped, never half-read. */
function readTracked(): TrackedMint[] {
  try {
    const parsed: unknown = JSON.parse(
      custodyValue("minted") ?? localStorage.getItem(STORE_KEY) ?? "[]",
    );
    if (!Array.isArray(parsed)) return [];
    return parsed.flatMap((entry) => {
      if (typeof entry !== "object" || entry === null) return [];
      const value = entry as Record<string, unknown>;
      const envelope = value.envelope as Record<string, unknown> | undefined;
      if (
        typeof value.asset !== "string" ||
        typeof value.symbol !== "string" ||
        typeof value.amount !== "string" ||
        typeof value.commitment !== "string" ||
        typeof value.payload !== "string" ||
        typeof envelope !== "object" ||
        envelope === null ||
        typeof envelope.view_ct !== "string" ||
        typeof envelope.spend_ct !== "string" ||
        typeof envelope.counter !== "number"
      ) {
        return [];
      }
      return [value as TrackedMint];
    });
  } catch {
    return [];
  }
}

