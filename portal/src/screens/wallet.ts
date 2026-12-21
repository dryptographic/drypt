import { formatUnits, shortHex } from "../format";
import { encodeQr, qrPath } from "../qr";
import { loadSettings } from "../settings";
import {
  answer,
  openedNote,
  randomCounter,
  randomHex,
  sealedOutput,
  type Address,
  type OpenedNote,
  type SealedOutput,
} from "../sealing.ts";
import {
  addNote,
  loadNotes,
  parseSealedNote,
  removeNote,
  saveNotes,
  type SealedNote,
  type StoredNote,
} from "../notes.ts";
import {
  addContact,
  loadContacts,
  removeContact,
  saveContacts,
  type Contact,
} from "../address-book.ts";
import { loadHistory, record, saveHistory, type HistoryEntry } from "../history.ts";
import { custodyValue, setCustodyValue } from "../custody.ts";
import { clearHoldings, publishHoldings, type Holding } from "../holdings.ts";
import { loadIdentity as storedIdentity, sameAddress } from "../identity.ts";
import { exact, object, text, wad } from "../json.ts";
import {
  draftBlock,
  fetchAssets,
  fetchNote,
  rpcDetail,
  submitBlock,
  type HandleEntry,
  type NoteView,
} from "../rpc";
import {
  lockSession,
  subscribeSession,
  unlockSession,
  unlockWatchSession,
  walletSession,
} from "../session.ts";
import { handleSearch } from "../handle-search.ts";
import { directoryBrowser, type DirectoryBrowser } from "../directory-browser.ts";
import { arm, copyControl, el, message, problem, screenHead, spinner } from "../ui.ts";
import { signReceive, verifyReceive, type WasmWallet, type WasmWatch } from "../wasm.ts";
import { decodeReceiveCard, encodeReceiveCard } from "../receive-card.ts";
import { clearWatchAccount, loadWatchAccount, saveWatchAccount } from "../watch.ts";
import { frozenCommitments, loadStakes } from "../stakes.ts";

const STORE_KEY = "drypt.tracked";
const COMMITMENT = /^[0-9a-fA-F]{64}$/;
/// Newest tracked commitments kept; the oldest fall off first.
const MAX_TRACKED = 200;
const HEX = /^([0-9a-fA-F]{2})+$/;
const NATIVE_ASSET = "00".repeat(32);

/** The commitments this browser watches, shared by the lookup and the list. */
type TrackedStore = {
  list: () => string[];
  track: (commitment: string) => void;
  untrack: (commitment: string) => void;
  subscribe: (listener: () => void) => () => void;
};

/** What the unlocked wallet knows about one stored note. */
type NoteState =
  | { kind: "opening" }
  | { kind: "held"; note: OpenedNote; onChain: boolean }
  /** Read by a view key: the amount and asset, never a nullifier. */
  | { kind: "watched"; amount: string; asset: string; onChain: boolean }
  | { kind: "foreign" }
  | { kind: "failed"; detail: string };

/** Display metadata for an asset id, from the node's registry. */
type AssetMeta = { symbol: string; name: string; decimals: number };

export function mountWallet(root: HTMLElement): () => void {
  const input = el("input", {
    name: "commitment",
    placeholder: "64 hex characters",
    spellcheck: "false",
    autocomplete: "off",
    "aria-label": "Note commitment",
  });
  const result = el("div", { class: "slot", "aria-live": "polite" });
  const lookup = el("button", { class: "button", type: "submit" }, "Look up");
  const form = el("form", { class: "lookup" }, input, lookup);

  let tracked = readTracked();
  /** Bumped per commitment so a slow lookup cannot overwrite a newer one. */
  const requestTokens = new Map<string, number>();
  /** Teardown for listeners the wallet cards register. */
  const cleanups: Array<() => void> = [];
  const trackedListeners = new Set<() => void>();

  function persistTracked(): void {
    const raw = JSON.stringify(tracked);
    if (!setCustodyValue("tracked", raw)) localStorage.setItem(STORE_KEY, raw);
  }

  function track(commitment: string): void {
    const normalized = commitment.toLowerCase();
    if (tracked.includes(normalized)) return;
    // Least recently tracked falls off first: the store is bounded so a long
    // session cannot grow it without limit.
    tracked = [...tracked, normalized].slice(-MAX_TRACKED);
    persistTracked();
    for (const listener of trackedListeners) listener();
  }

  function untrack(commitment: string): void {
    if (!tracked.includes(commitment)) return;
    tracked = tracked.filter((entry) => entry !== commitment);
    persistTracked();
    for (const listener of trackedListeners) listener();
  }

  async function check(commitment: string, status: HTMLElement): Promise<void> {
    const token = (requestTokens.get(commitment) ?? 0) + 1;
    requestTokens.set(commitment, token);
    try {
      const note = await fetchNote(commitment);
      if (requestTokens.get(commitment) !== token) return;
      status.textContent = note ? `index ${note.index}` : "not on chain";
      if (note) status.dataset.tone = "ok";
    } catch (error) {
      if (requestTokens.get(commitment) !== token) return;
      status.textContent = rpcDetail(error);
      status.dataset.tone = "error";
    }
  }

  const store: TrackedStore = {
    list: () => tracked,
    track,
    untrack,
    subscribe(listener) {
      trackedListeners.add(listener);
      return () => trackedListeners.delete(listener);
    },
  };

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const commitment = input.value.trim();
    if (!COMMITMENT.test(commitment)) {
      result.replaceChildren(problem("Not a commitment", "A note commitment is 32 bytes of hex."));
      return;
    }
    lookup.disabled = true;
    result.replaceChildren(spinner("Asking the node…"));
    fetchNote(commitment)
      .then((note) => result.replaceChildren(noteView(commitment, note, track)))
      .catch((error: unknown) => result.replaceChildren(problem("Lookup failed", rpcDetail(error))))
      .finally(() => {
        lookup.disabled = false;
      });
  });

  root.append(
    screenHead(
      "Wallet",
      "Everything you hold",
      "One place for your coins, your address and your @handle. The node sees sealed notes, never your name.",
    ),
    ...walletCards(store, check, cleanups),
    el(
      "section",
      { class: "card" },
      el("h2", {}, "Find a note"),
      el(
        "p",
        { class: "card-note" },
        "Already have a commitment from a sender? Check whether the node has it and watch it here.",
      ),
      form,
      result,
    ),
  );
  return () => {
    for (const cleanup of cleanups) cleanup();
  };
}

/**
 * The wallet proper: one phrase unlocks the page, the notes you hold live in
 * this browser, and spending picks one of them and keeps the change.
 *
 * A note is only reachable with its sealed ciphertext, so custody is the whole
 * game: the sender hands over JSON, the recipient imports it, and every spend
 * stores its change output back into the same store.
 */
function walletCards(
  store: TrackedStore,
  check: (commitment: string, status: HTMLElement) => Promise<void>,
  cleanups: Array<() => void>,
): HTMLElement[] {
  const phrase = el("input", {
    name: "phrase",
    type: "password",
    spellcheck: "false",
    autocomplete: "off",
    placeholder: "recovery phrase",
    "aria-label": "Recovery phrase",
  });
  const unlock = el("button", { class: "button", type: "button" }, "Unlock");
  // The phrase lives in a form so password managers can pair it and Enter
  // submits; the action stays the one the button runs.
  const phraseForm = el("form", {}, phrase);
  phraseForm.addEventListener("submit", (event) => {
    event.preventDefault();
    unlock.click();
  });
  const unlockFeedback = el("p", { class: "feedback", "aria-live": "polite" });
  const sessionSlot = el("div", { class: "slot" });
  const holdingsSlot = el("div", { class: "slot" });

  const notesList = el("ul", { class: "notes" });
  const importInput = el("textarea", {
    name: "sealed",
    rows: "2",
    spellcheck: "false",
    placeholder: '{"envelope":{"view_ct":"…","spend_ct":"…","counter":0},"payload":"…"}',
    "aria-label": "Sealed note JSON",
  });
  const importButton = el("button", { class: "button ghost", type: "button" }, "Import note");
  const notesFeedback = el("p", { class: "feedback", "aria-live": "polite" });

  const noteSelect = el("select", { name: "note", "aria-label": "Note to spend" });
  const cardInput = el("input", {
    name: "card",
    placeholder: "signed card JSON",
    spellcheck: "false",
    autocomplete: "off",
    "aria-label": "Signed receive card",
  });
  const useCard = el("button", { class: "button ghost", type: "button" }, "Use card");
  const toView = hexField("recipient view key");
  const toSpend = hexField("recipient spend key");
  const amount = el("input", {
    name: "amount",
    placeholder: "base units",
    inputmode: "numeric",
    "aria-label": "Amount in base units",
  });
  const send = el("button", { class: "button", type: "button" }, "Send");
  send.disabled = true;
  const sendFeedback = el("p", { class: "feedback", "aria-live": "polite" });
  // A card is checked by the wasm verifier against the address it names, so
  // the filled-in keys are the signed ones, never the pasted ones.
  useCard.addEventListener("click", () => {
    void (async () => {
      try {
        const card = decodeReceiveCard(cardInput.value.trim());
        const verified = await verifyReceive(encodeReceiveCard(card));
        if (!verified) {
          throw new Error("This build cannot check cards. Rebuild the wasm bundle with `pnpm wasm`.");
        }
        toView.value = verified.address.view_pk;
        toSpend.value = verified.address.spend_pk;
        cardInput.value = "";
        clearReview();
        sendFeedback.textContent = verified.handle
          ? `Card from @${verified.handle}: the recipient keys are filled in.`
          : "Card checked: the recipient keys are filled in.";
        delete sendFeedback.dataset.tone;
      } catch (error) {
        sendFeedback.textContent = message(error);
        sendFeedback.dataset.tone = "error";
      }
    })();
  });
  const receipt = el("div", { class: "slot", "aria-live": "polite" });
  const reviewSlot = el("div", { class: "slot", "aria-live": "polite" });
  const receiveSlot = el("div", { class: "slot" });
  const contactsSlot = el("div", { class: "slot" });
  const activitySlot = el("div", { class: "slot" });

  let wallet: WasmWallet | null = null;
  /** Set instead of `wallet` when the session is a watch: no spend path. */
  let watch: WasmWatch | null = null;
  let own: Address | null = null;
  /** The Send card, hidden while watching; assigned before the first paint. */
  let sendCard: HTMLElement | null = null;
  /** The people directory; hidden with Send because picking fills its fields. */
  let peopleCard: HTMLElement | null = null;
  /** The people directory's controller, so it loads only once a wallet is open. */
  let directory: DirectoryBrowser | null = null;
  /** Whether the directory has been asked for yet. */
  let directoryLoaded = false;
  /** The import form; hidden while watching, which cannot import. */
  let importCard: HTMLElement | null = null;
  /** The notes list card; hidden with the rest of the money while locked. */
  let activityCard: HTMLElement | null = null;
  /** The last signed card, reused while its second and handle are unchanged. */
  let lastCard: { key: string; text: string } | null = null;
  let notes: StoredNote[] = loadNotes();
  let contacts: Contact[] = loadContacts();
  let activity: HistoryEntry[] = loadHistory();
  let registry = new Map<string, AssetMeta>();
  let myHandle: string | null = null;
  const opened = new Map<string, NoteState>();
  /** Staked notes are frozen: marked here, and never offered to Send. */
  const frozenStakes = loadStakes();
  const frozen = frozenCommitments(frozenStakes);
  const frozenUnlock = new Map(
    frozenStakes.map((stake) => [stake.commitment, stake.unlock_height]),
  );
  /** Bumped on every unlock so an in-flight open cannot cross wallets. */
  let generation = 0;

  /**
   * Mirrors the notes this screen really opened into the shared list: only a
   * note the commitment proved ours, and that the node holds, is spendable.
   */
  function syncHoldings(): void {
    const held: Holding[] = [];
    for (const state of opened.values()) {
      if (state.kind !== "held" || !state.onChain) continue;
      held.push({ ...state.note, onChain: true });
    }
    publishHoldings(held);
  }

  function unit(asset: string): string {
    if (asset === NATIVE_ASSET) return registry.get(NATIVE_ASSET)?.symbol ?? "drypt";
    return registry.get(asset)?.symbol ?? shortHex(asset);
  }

  /** The asset's decimals from the registry, or null when it is unknown. */
  function decimalsOf(asset: string): number | null {
    const places = registry.get(asset)?.decimals;
    return typeof places === "number" && Number.isSafeInteger(places) && places >= 0 ? places : null;
  }

  /** An amount in its asset's own decimals (raw base units when unknown). */
  function amountNumber(asset: string, raw: string | bigint): string {
    const value = typeof raw === "bigint" ? raw : BigInt(raw);
    const places = decimalsOf(asset);
    return places === null ? value.toString() : formatUnits(value, places);
  }

  function amountText(asset: string, raw: string | bigint): string {
    return `${amountNumber(asset, raw)} ${unit(asset)}`;
  }

  /** Whether the user asked amounts to be masked. */
  function masked(): boolean {
    return loadSettings().hideBalances;
  }

  function persist(): string | null {
    try {
      saveNotes(notes);
      return null;
    } catch (error) {
      return `Could not save notes: ${message(error)}`;
    }
  }

  function render(): void {
    renderSession();
    renderHoldings();
    renderNotes();
    renderSelect();
    renderReceive();
    renderContacts();
    renderActivity();
    send.disabled = !wallet || notes.length === 0;
    // Until a phrase (or a watch) is in this session, only the unlock card is
    // shown: nothing a locked wallet has not earned is laid out below it.
    const locked = !wallet && !watch;
    receiveSlot.hidden = locked;
    holdingsSlot.hidden = locked;
    activitySlot.hidden = locked;
    contactsSlot.hidden = locked;
    if (activityCard) activityCard.hidden = locked;
    // A watch has no spend path, so the whole Send card goes away rather
    // than sitting there disabled; the directory goes with it.
    if (sendCard) sendCard.hidden = locked || watch !== null;
    if (peopleCard) peopleCard.hidden = locked || watch !== null;
    if (importCard) importCard.hidden = locked || watch !== null;
    // The directory is public node state, asked for on the first full unlock
    // rather than while the wallet is locked or read-only.
    if (wallet && !directoryLoaded && directory) {
      directoryLoaded = true;
      void directory.load();
    }
  }

  /** The unlock card, or the portfolio once a phrase (or a watch) is in this session. */
  function renderSession(): void {
    if ((!wallet && !watch) || !own) {
      const saved = loadWatchAccount();
      const watchKey = el("input", {
        name: "view-key",
        placeholder: "64-byte view key (hex)",
        spellcheck: "false",
        autocomplete: "off",
        "aria-label": "View key",
      });
      const watchAddress = el("input", {
        name: "watch-address",
        placeholder: '{"view_pk":"…","spend_pk":"…"}',
        spellcheck: "false",
        autocomplete: "off",
        "aria-label": "Address to watch",
      });
      // The address is public; a saved view key never re-enters the DOM.
      // Watching with the field empty reuses the saved key.
      if (saved) {
        watchAddress.value = JSON.stringify(saved.address);
        watchKey.placeholder = "saved view key · type a new one to replace it";
      }
      const watchButton = el("button", { class: "button ghost", type: "button" }, "Watch");
      const forgetWatch = el("button", { class: "button ghost", type: "button" }, "Forget saved watch");
      forgetWatch.hidden = saved === null;
      forgetWatch.addEventListener("click", () => {
        clearWatchAccount();
        render();
      });
      const watchFeedback = el("p", { class: "feedback", "aria-live": "polite" });
      watchButton.addEventListener("click", () => {
        void (async () => {
          watchButton.disabled = true;
          watchFeedback.textContent = "Loading the view key…";
          delete watchFeedback.dataset.tone;
          try {
            const viewKey = watchKey.value.trim() || saved?.view_key || "";
            if (!viewKey) throw new Error("Paste a view key, or save one first.");
            const address = pastedAddress(watchAddress.value.trim());
            const session = await unlockWatchSession(viewKey, address);
            if (!session) {
              throw new Error("This wallet bundle is older than watches. Rebuild it with `pnpm wasm`.");
            }
            saveWatchAccount({ view_key: viewKey.toLowerCase(), address });
            watchKey.value = "";
            watchFeedback.textContent = "Watching. This page reads incoming notes and cannot spend them.";
            watchFeedback.dataset.tone = "ok";
            generation += 1;
            opened.clear();
            clearHoldings();
            wallet = null;
            watch = session.wallet;
            own = session.address;
            render();
            loadIdentity();
            for (const note of [...notes]) void openStored(note);
          } catch (error) {
            watchFeedback.textContent = message(error);
            watchFeedback.dataset.tone = "error";
          } finally {
            watchButton.disabled = false;
          }
        })();
      });
      sessionSlot.replaceChildren(
        el(
          "section",
          { class: "card form" },
          el("h2", {}, "Unlock your wallet"),
          el(
            "p",
            { class: "card-note" },
            "Your recovery phrase stays in this page and derives your keys once. Every screen shares the unlocked wallet until you lock it.",
          ),
          el(
            "div",
            { class: "form-row" },
            el("label", { class: "field" }, el("span", {}, "Recovery phrase"), phraseForm),
          ),
          el("div", { class: "actions" }, unlock),
          unlockFeedback,
          el(
            "details",
            { class: "watch-disclosure" },
            el("summary", {}, "Watch an address"),
            el(
              "p",
              { class: "card-note" },
              "Read what arrives at an address with its view key alone. A watch cannot send, claim a handle or import a note.",
            ),
            el(
              "div",
              { class: "form-row" },
              el("label", { class: "field" }, el("span", {}, "View key"), watchKey),
              el("label", { class: "field" }, el("span", {}, "Address"), watchAddress),
            ),
            el("div", { class: "actions" }, watchButton, forgetWatch),
            watchFeedback,
          ),
        ),
      );
      return;
    }
    const totals = new Map<string, bigint>();
    for (const note of notes) {
      const state = opened.get(note.commitment);
      if (!state || (state.kind !== "held" && state.kind !== "watched") || !state.onChain) continue;
      const asset = state.kind === "held" ? state.note.asset : state.asset;
      const amount = state.kind === "held" ? state.note.amount : state.amount;
      totals.set(asset, (totals.get(asset) ?? 0n) + BigInt(amount));
    }
    const native = totals.get(NATIVE_ASSET) ?? 0n;
    const others = [...totals.keys()].filter((asset) => asset !== NATIVE_ASSET).length;
    const stats = el("dl", { class: "stats" });
    for (const [label, value] of [
      ["address", `${shortHex(own.view_pk)} / ${shortHex(own.spend_pk)}`],
      ["notes", String(notes.length)],
      ["assets", String(totals.size)],
      ["handle", myHandle ? `@${myHandle}` : "not claimed"],
    ]) {
      stats.append(el("div", { class: "pair" }, el("dt", {}, label), el("dd", {}, value)));
    }
    const lock = el("button", { class: "button ghost", type: "button" }, "Lock wallet");
    lock.addEventListener("click", () => {
      lockSession();
    });
    sessionSlot.replaceChildren(
      el(
        "article",
        { class: "card portfolio-card" },
        el(
          "header",
          { class: "vault-head" },
          el(
            "div",
            {},
            el("p", { class: "eyebrow" }, "Your wallet"),
            el("p", { class: "hero-number" }, masked() ? "•••" : amountText(NATIVE_ASSET, native)),
            el(
              "p",
              { class: "card-note" },
              others === 0
                ? "plus any issued assets below"
                : `plus ${others} issued asset${others === 1 ? "" : "s"} below`,
            ),
          ),
          el("span", { class: watch ? "chip" : "chip ok" }, watch ? "watch only" : "unlocked"),
        ),
        stats,
        el(
          "div",
          { class: "actions" },
          copyControl(JSON.stringify(own), "Copy your address"),
          lock,
        ),
      ),
    );
  }

  /** One row per asset you actually hold, with its symbol and total. */
  function renderHoldings(): void {
    const totals = new Map<string, { amount: bigint; count: number }>();
    for (const note of notes) {
      const state = opened.get(note.commitment);
      if (!state || (state.kind !== "held" && state.kind !== "watched") || !state.onChain) continue;
      const asset = state.kind === "held" ? state.note.asset : state.asset;
      const amount = state.kind === "held" ? state.note.amount : state.amount;
      const entry = totals.get(asset) ?? { amount: 0n, count: 0 };
      entry.amount += BigInt(amount);
      entry.count += 1;
      totals.set(asset, entry);
    }
    const list = el("ul", { class: "holding-list" });
    if (totals.size === 0) {
      list.append(
        el(
          "li",
          {},
          el(
            "div",
            { class: "empty" },
            "Nothing here yet. Mint a coin, receive one at your address, or import a sealed note.",
          ),
        ),
      );
    }
    for (const [asset, entry] of totals) {
      const meta = registry.get(asset);
      list.append(
        el(
          "li",
          { class: "holding-row" },
          el("span", { class: "asset-symbol" }, unit(asset)),
          el("span", { class: "asset-name" }, meta?.name ?? shortHex(asset)),
          el("span", { class: "grow" }),
          el("span", { class: "holding-amount" }, masked() ? "•••" : amountNumber(asset, entry.amount)),
          el("span", { class: "note-status" }, `${entry.count} note${entry.count === 1 ? "" : "s"}`),
        ),
      );
    }
    holdingsSlot.replaceChildren(
      el(
        "section",
        { class: "card" },
        el("h2", {}, "Holdings"),
        el(
          "p",
          { class: "card-note" },
          "Grouped by asset from the notes this browser can open. Amounts are in each asset's base units.",
        ),
        list,
      ),
    );
  }

  /**
   * One row per commitment: a stored note carries its sealed ciphertext and
   * removal; a commitment that is only tracked shows its on-chain status.
   */
  function renderNotes(): void {
    notesList.replaceChildren();
    const stored = new Map(notes.map((note) => [note.commitment, note]));
    const commitments = [...new Set([...stored.keys(), ...store.list()])];
    if (commitments.length === 0) {
      notesList.append(
        el(
          "li",
          {},
          el(
            "div",
            { class: "empty" },
            "No notes yet. Import the sealed note a sender gave you, mint a coin, or share your address so someone can send you one.",
          ),
        ),
      );
      return;
    }
    for (const commitment of commitments) {
      const note = stored.get(commitment);
      const state = opened.get(commitment);
      const unlock = frozenUnlock.get(commitment);
      const status = el(
        "span",
        { class: "note-status" },
        unlock !== undefined
          ? `frozen · unlocks at ${unlock}`
          : note
            ? describe(state, (asset, raw) => (masked() ? "•••" : amountNumber(asset, raw)))
            : "checking…",
      );
      if (unlock !== undefined) status.dataset.tone = "warn";
      else if (state?.kind === "held" && state.onChain) status.dataset.tone = "ok";
      const row = el(
        "li",
        { class: "note-row" },
        el("code", { title: commitment }, shortHex(commitment)),
        el("span", { class: "grow" }),
        status,
      );
      if (note) {
        row.append(
          copyControl(JSON.stringify(note.sealed), "Copy sealed note"),
          removeControl(commitment),
        );
      } else {
        const remove = el(
          "button",
          { class: "copy danger", type: "button", "aria-label": `Stop tracking ${shortHex(commitment)}` },
          "remove",
        );
        remove.addEventListener("click", () => store.untrack(commitment));
        row.append(remove);
        void check(commitment, status);
      }
      notesList.append(row);
    }
  }

  function renderSelect(): void {
    const previous = noteSelect.value;
    noteSelect.replaceChildren();
    for (const note of notes) {
      // A staked note is frozen until its unbond: Send must not offer it.
      if (frozen.has(note.commitment)) continue;
      const state = opened.get(note.commitment);
      const label =
        state?.kind === "held"
          ? `${shortHex(note.commitment)} · ${masked() ? "•••" : amountText(state.note.asset, state.note.amount)}`
          : state?.kind === "watched"
            ? `${shortHex(note.commitment)} · ${masked() ? "•••" : amountText(state.asset, state.amount)}`
            : shortHex(note.commitment);
      noteSelect.append(el("option", { value: note.commitment }, label));
    }
    if (noteSelect.options.length === 0) {
      noteSelect.append(el("option", { value: "", disabled: "" }, "No spendable note"));
    }
    if (notes.some((note) => note.commitment === previous)) noteSelect.value = previous;
  }

  function removeControl(commitment: string): HTMLElement {
    const button = el(
      "button",
      { class: "copy danger", type: "button", "aria-label": `Forget ${shortHex(commitment)}` },
      "remove",
    );
    const forget = (): void => {
      const previous = notes;
      notes = removeNote(notes, commitment);
      opened.delete(commitment);
      store.untrack(commitment);
      syncHoldings();
      const failure = persist();
      if (failure) {
        notes = previous;
        notesFeedback.textContent = failure;
        notesFeedback.dataset.tone = "error";
      }
      render();
    };
    // Every stored note is money, held or not: the first click only arms,
    // the second removes.
    arm(button, forget);
    return button;
  }

  /** A watch answer: the amount and asset, or null when the note is not ours. */
  function watchedNote(raw: string): { amount: string; asset: string } | null {
    const value = answer(raw);
    exact(value, "watch answer", ["note"]);
    if (value.note === null) return null;
    const note = object(value.note, "watch note");
    exact(note, "watch note", ["amount", "asset", "rho", "spend_pk", "view_pk"]);
    return {
      amount: wad(note.amount, "watch note.amount"),
      asset: text(note.asset, "watch note.asset"),
    };
  }

  async function openStored(note: StoredNote): Promise<void> {
    const active = wallet;
    const watching = watch;
    if (!active && !watching) return;
    const current = opened.get(note.commitment);
    if (current?.kind === "held" || current?.kind === "watched") return;
    const token = generation;
    opened.set(note.commitment, { kind: "opening" });
    // Only the notes list shows the opening state: repainting every region
    // here would be thrown away by the render at the end of the await.
    renderNotes();
    try {
      if (active) {
        const read = openedNote(active.open_note(JSON.stringify(note.sealed)));
        if (read.commitment !== note.commitment) {
          // ML-KEM decapsulation rejects implicitly, so the commitment, not an
          // error, is what proves the note is really addressed to this wallet.
          opened.set(note.commitment, { kind: "foreign" });
        } else {
          const onChain = await fetchNote(note.commitment);
          opened.set(note.commitment, { kind: "held", note: read, onChain: onChain !== null });
          syncHoldings();
        }
      } else if (watching) {
        const read = watchedNote(watching.open_note(JSON.stringify(note.sealed)));
        if (!read) {
          opened.set(note.commitment, { kind: "foreign" });
        } else {
          const onChain = await fetchNote(note.commitment);
          opened.set(note.commitment, {
            kind: "watched",
            amount: read.amount,
            asset: read.asset,
            onChain: onChain !== null,
          });
        }
      }
    } catch (error) {
      opened.set(note.commitment, { kind: "failed", detail: message(error) });
    }
    if (token === generation) render();
  }

  async function loadRegistry(): Promise<void> {
    try {
      const assets = await fetchAssets();
      registry = new Map(
        assets.map((asset) => [
          asset.id,
          { symbol: asset.symbol, name: asset.name, decimals: asset.decimals },
        ]),
      );
    } catch {
      // The wallet works without display metadata; ids stay readable.
    }
  }

  /**
   * The @handle this wallet claimed at the gate. It is read from custody, not
   * from the node: the name is bound to the address, and the gate already
   * proved that binding.
   */
  function loadIdentity(): void {
    const identity = storedIdentity();
    myHandle = identity && own && sameAddress(identity.address, own) ? identity.handle : null;
    render();
  }

  /**
   * A signed card for this address, cached for the second it was issued in.
   * Null when the wallet cannot sign (a watch) or the bundle predates cards.
   */
  function signedCard(): string | null {
    if (!wallet?.sign_receive || !own) return null;
    const issued = Math.floor(Date.now() / 1000);
    const key = `${own.view_pk}:${issued}:${myHandle ?? ""}`;
    if (lastCard?.key === key) return lastCard.text;
    try {
      const signed = signReceive(wallet, {
        ...(myHandle ? { handle: myHandle } : {}),
        issued,
      });
      if (!signed) return null;
      const text = encodeReceiveCard({
        address: signed.card.address,
        handle: signed.card.handle,
        issued: signed.card.issued,
        verifying_key: signed.verifying_key,
        signature: signed.signature,
      });
      lastCard = { key, text };
      return text;
    } catch {
      // A signing failure must not cost the plain address QR.
      return null;
    }
  }

  /** Your address as a scannable mark, so a sender copies it exactly. */
  function renderReceive(): void {
    if (!own) {
      receiveSlot.replaceChildren();
      return;
    }
    const address = JSON.stringify(own);
    const card = signedCard();
    // Two post-quantum keys are kilobytes of text: no QR code holds an
    // address (or a signed card), so the code carries the short handle when
    // there is one and everything else travels as copyable text. The payload
    // is plain text, not a drypt:// scheme, so any camera can display it.
    const mark = myHandle ? `@${myHandle}` : null;
    let svg: SVGSVGElement | null = null;
    if (mark) {
      const code = encodeQr(mark);
      svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      svg.setAttribute("viewBox", `0 0 ${code.size} ${code.size}`);
      svg.setAttribute("class", "receive-qr");
      svg.setAttribute("role", "img");
      svg.setAttribute("aria-label", `QR code for @${myHandle}`);
      const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
      path.setAttribute("d", qrPath(code));
      path.setAttribute("shape-rendering", "crispEdges");
      svg.append(path);
    }
    const actions = el("div", { class: "actions" }, copyControl(address, "Copy your address"));
    if (card) actions.append(copyControl(card, "Copy your signed card"));
    if (myHandle) actions.append(copyControl(`@${myHandle}`, "Copy your handle"));
    receiveSlot.replaceChildren(
      el(
        "section",
        { class: "card" },
        el("h2", {}, "Receive"),
        el(
          "p",
          { class: "card-note" },
          card
            ? myHandle
              ? `@${myHandle} · the signed card names your address, and a sender can paste it into Send.`
              : "The signed card names your address, and a sender can paste it into Send."
            : myHandle
              ? `@${myHandle} · share this address, or the code beside it.`
              : "Share this address with whoever is sending you money.",
        ),
        el(
          "div",
          { class: "receive-grid" },
          ...(svg ? [svg] : []),
          el(
            "div",
            {},
            el(
              "dl",
              { class: "stats" },
              el("div", { class: "pair" }, el("dt", {}, "view key"), el("dd", {}, own.view_pk)),
              el("div", { class: "pair" }, el("dt", {}, "spend key"), el("dd", {}, own.spend_pk)),
            ),
            actions,
          ),
        ),
      ),
    );
  }

  function persistContacts(): string | null {
    try {
      saveContacts(contacts);
      return null;
    } catch (error) {
      return `Could not save contacts: ${message(error)}`;
    }
  }

  function persistActivity(): void {
    try {
      saveHistory(activity);
    } catch (error) {
      notesFeedback.textContent = `Could not save activity: ${message(error)}`;
      notesFeedback.dataset.tone = "error";
    }
  }

  /** Appends one line of activity and persists it beside the notes. */
  function noteActivity(entry: HistoryEntry): void {
    activity = record(activity, entry);
    persistActivity();
    renderActivity();
  }

  /** A counterparty as a person reads it: @handle, address keys or hex. */
  function counterpartyLabel(raw: string): string {
    if (raw.startsWith("@")) return raw;
    try {
      const value = JSON.parse(raw) as { view_pk?: unknown; spend_pk?: unknown };
      if (typeof value.view_pk === "string" && typeof value.spend_pk === "string") {
        return `${shortHex(value.view_pk)}/${shortHex(value.spend_pk)}`;
      }
    } catch {
      // Not an address: show it as it was recorded.
    }
    return shortHex(raw);
  }

  /** Saved recipients, and the form that adds one. */
  function renderContacts(): void {
    const labelInput = el("input", {
      name: "contact-label",
      placeholder: "Alice",
      autocomplete: "off",
      "aria-label": "Contact name",
    });
    const viewInput = hexField("contact view key");
    const spendInput = hexField("contact spend key");
    const feedback = el("p", { class: "feedback", "aria-live": "polite" });
    const save = el("button", { class: "button", type: "button" }, "Save contact");
    save.addEventListener("click", () => {
      const contact: Contact = {
        label: labelInput.value.trim(),
        view_pk: viewInput.value.trim().toLowerCase(),
        spend_pk: spendInput.value.trim().toLowerCase(),
      };
      if (!contact.label) {
        feedback.textContent = "Give the contact a name.";
        feedback.dataset.tone = "error";
        return;
      }
      if (!HEX.test(contact.view_pk) || !HEX.test(contact.spend_pk)) {
        feedback.textContent = "An address is two hex keys: view and spend.";
        feedback.dataset.tone = "error";
        return;
      }
      const previous = contacts;
      contacts = addContact(contacts, contact);
      const failure = persistContacts();
      if (failure) {
        contacts = previous;
        feedback.textContent = failure;
        feedback.dataset.tone = "error";
        return;
      }
      labelInput.value = "";
      viewInput.value = "";
      spendInput.value = "";
      feedback.textContent = `Saved ${contact.label}.`;
      feedback.dataset.tone = "ok";
      renderContacts();
    });
    const list = el("ul", { class: "notes" });
    if (contacts.length === 0) {
      list.append(
        el(
          "li",
          {},
          el(
            "div",
            { class: "empty" },
            "No saved recipients. Add one so a send is a name, not two long keys.",
          ),
        ),
      );
    }
    for (const contact of contacts) {
      const use = el(
        "button",
        { class: "copy", type: "button", "aria-label": `Use ${contact.label}` },
        "use",
      );
      use.addEventListener("click", () => {
        toView.value = contact.view_pk;
        toSpend.value = contact.spend_pk;
        clearReview();
        sendFeedback.textContent = `Sending to ${contact.label}.`;
        delete sendFeedback.dataset.tone;
      });
      const remove = el(
        "button",
        { class: "copy danger", type: "button", "aria-label": `Remove ${contact.label}` },
        "remove",
      );
      remove.addEventListener("click", () => {
        contacts = removeContact(contacts, contact.view_pk, contact.spend_pk);
        persistContacts();
        renderContacts();
      });
      list.append(
        el(
          "li",
          { class: "note-row" },
          el("span", { class: "grow" }, contact.label),
          el("code", { title: contact.spend_pk }, shortHex(contact.view_pk)),
          use,
          remove,
        ),
      );
    }
    contactsSlot.replaceChildren(
      el(
        "section",
        { class: "card form" },
        el("h2", {}, "Address book"),
        el(
          "p",
          { class: "card-note" },
          "People you send to, saved in the same custody as your notes.",
        ),
        list,
        el(
          "div",
          { class: "form-row" },
          el("label", { class: "field" }, el("span", {}, "Name"), labelInput),
          el("label", { class: "field" }, el("span", {}, "View key"), viewInput),
          el("label", { class: "field" }, el("span", {}, "Spend key"), spendInput),
        ),
        el("div", { class: "actions" }, save),
        feedback,
      ),
    );
  }

  /** The last few things this browser did with money, newest first. */
  function renderActivity(): void {
    const list = el("ul", { class: "notes" });
    if (activity.length === 0) {
      list.append(
        el(
          "li",
          {},
          el(
            "div",
            { class: "empty" },
            "Nothing yet. Sends and imports land here with the block that settled them.",
          ),
        ),
      );
    }
    for (const entry of activity.slice(0, 20)) {
      const when = new Date(entry.at).toLocaleString();
      const detail = [
        entry.counterparty ? counterpartyLabel(entry.counterparty) : null,
        entry.height === undefined ? null : `height ${entry.height}`,
        entry.block ? shortHex(entry.block) : null,
      ]
        .filter((part): part is string => part !== null)
        .join(" · ");
      list.append(
        el(
          "li",
          { class: "note-row" },
          el("span", { class: "chip ok" }, entry.kind),
          el("span", { class: "grow" }, masked() ? "•••" : amountText(entry.asset, entry.amount)),
          el("span", { class: "note-status", title: when }, detail || when),
        ),
      );
    }
    activitySlot.replaceChildren(el("h3", {}, "Recent activity"), list);
  }

  unlock.addEventListener("click", () => {
    if (!phrase.value.trim()) {
      unlockFeedback.textContent = "Enter your recovery phrase.";
      unlockFeedback.dataset.tone = "error";
      return;
    }
    unlock.disabled = true;
    unlockFeedback.textContent = "Deriving your keys…";
    delete unlockFeedback.dataset.tone;
    unlockSession(phrase.value)
      .then(async (session) => {
        if (!session) {
          unlockFeedback.textContent =
            "The wallet bundle is unavailable. Build it with `pnpm wasm`; without it the portal keeps the node over HTTP and cannot spend.";
          unlockFeedback.dataset.tone = "error";
          return;
        }
        phrase.value = "";
        unlockFeedback.textContent = "Unlocked. The phrase stays in this page.";
        unlockFeedback.dataset.tone = "ok";
        generation += 1;
        opened.clear();
        clearHoldings();
        wallet = session.mode === "full" ? session.wallet : null;
        watch = null;
        own = session.address;
        render();
        loadIdentity();
        for (const note of [...notes]) void openStored(note);
      })
      .catch((error: unknown) => {
        unlockFeedback.textContent = message(error);
        unlockFeedback.dataset.tone = "error";
      })
      .finally(() => {
        unlock.disabled = false;
      });
  });

  importButton.addEventListener("click", () => {
    void runImport();
  });

  async function runImport(): Promise<void> {
    const active = wallet;
    if (!active) {
      notesFeedback.textContent = watch
        ? "Importing a note needs a full wallet; this page is watching only."
        : "Unlock your wallet first: opening a note needs your keys.";
      notesFeedback.dataset.tone = "error";
      return;
    }
    let sealed: SealedNote;
    try {
      sealed = parseSealedNote(importInput.value.trim());
    } catch (error) {
      notesFeedback.textContent = message(error);
      notesFeedback.dataset.tone = "error";
      return;
    }
    importButton.disabled = true;
    notesFeedback.textContent = "Opening the note…";
    delete notesFeedback.dataset.tone;
    try {
      const note = openedNote(active.open_note(JSON.stringify(sealed)));
      if (!(await fetchNote(note.commitment))) {
        throw new Error("The node has no note with that commitment yet.");
      }
      const already = notes.some((entry) => entry.commitment === note.commitment);
      const previous = notes;
      notes = addNote(notes, { commitment: note.commitment, sealed });
      const failure = persist();
      if (failure) {
        notes = previous;
        throw new Error(failure);
      }
      opened.set(note.commitment, { kind: "held", note, onChain: true });
      syncHoldings();
      importInput.value = "";
      notesFeedback.textContent = already
        ? "Already held · refreshed."
        : `Imported · ${amountText(note.asset, note.amount)}.`;
      notesFeedback.dataset.tone = "ok";
      store.track(note.commitment);
      noteActivity({
        kind: "receive",
        at: Date.now(),
        asset: note.asset,
        amount: note.amount,
        commitment: note.commitment,
        counterparty: "imported note",
      });
      render();
    } catch (error) {
      notesFeedback.textContent = rpcDetail(error);
      notesFeedback.dataset.tone = "error";
    } finally {
      importButton.disabled = false;
    }
  }

  /** What the review card is about to do; null until Send is pressed. */
  type SendPlan = {
    commitment: string;
    state: Extract<NoteState, { kind: "held" }>;
    to: Address;
    sending: bigint;
    total: bigint;
  };

  let planned: SendPlan | null = null;

  function clearReview(): void {
    planned = null;
    reviewSlot.replaceChildren();
  }

  /** Validates the form; null means the feedback already says what is wrong. */
  function planSend(): SendPlan | null {
    if (!wallet || !own) return null;
    const commitment = noteSelect.value;
    const state = opened.get(commitment);
    if (state?.kind !== "held" || !state.onChain) {
      sendFeedback.textContent = "Pick a note that is on chain.";
      sendFeedback.dataset.tone = "error";
      return null;
    }
    const to = { view_pk: toView.value.trim(), spend_pk: toSpend.value.trim() };
    if (!HEX.test(to.view_pk) || !HEX.test(to.spend_pk)) {
      sendFeedback.textContent = "The recipient address is hex: a view key and a spend key.";
      sendFeedback.dataset.tone = "error";
      return null;
    }
    if (!/^(0|[1-9][0-9]*)$/.test(amount.value.trim())) {
      sendFeedback.textContent = "The amount is a whole number of base units.";
      sendFeedback.dataset.tone = "error";
      return null;
    }
    const sending = BigInt(amount.value.trim());
    const total = BigInt(state.note.amount);
    if (sending === 0n) {
      sendFeedback.textContent = "The amount is zero.";
      sendFeedback.dataset.tone = "error";
      return null;
    }
    if (sending > total) {
      sendFeedback.textContent = "The amount exceeds the note.";
      sendFeedback.dataset.tone = "error";
      return null;
    }
    return { commitment, state, to, sending, total };
  }

  send.addEventListener("click", () => {
    const plan = planSend();
    if (!plan) return;
    planned = plan;
    const change = plan.total - plan.sending;
    const confirm = el("button", { class: "button", type: "button" }, "Confirm & send");
    const cancel = el("button", { class: "button ghost", type: "button" }, "Cancel");
    confirm.addEventListener("click", () => {
      if (planned !== plan) return;
      confirm.disabled = true;
      cancel.disabled = true;
      void runSend(plan).finally(() => {
        confirm.disabled = false;
        cancel.disabled = false;
      });
    });
    cancel.addEventListener("click", clearReview);
    reviewSlot.replaceChildren(
      el(
        "section",
        { class: "card review" },
        el("h3", {}, "Review this payment"),
        el(
          "dl",
          { class: "stats" },
          el(
            "div",
            { class: "pair" },
            el("dt", {}, "to"),
            el("dd", {}, `${shortHex(plan.to.view_pk)} / ${shortHex(plan.to.spend_pk)}`),
          ),
          el(
            "div",
            { class: "pair" },
            el("dt", {}, "amount"),
            el("dd", {}, amountText(plan.state.note.asset, plan.sending)),
          ),
          el("div", { class: "pair" }, el("dt", {}, "from note"), el("dd", {}, shortHex(plan.commitment))),
          el(
            "div",
            { class: "pair" },
            el("dt", {}, "change back"),
            el("dd", {}, amountText(plan.state.note.asset, change)),
          ),
        ),
        el(
          "p",
          { class: "card-note" },
          "Nothing has been submitted yet. The note is spent when you confirm.",
        ),
        el("div", { class: "actions" }, confirm, cancel),
      ),
    );
    confirm.focus();
  });

  for (const input of [noteSelect, toView, toSpend, amount]) {
    input.addEventListener("input", clearReview);
    input.addEventListener("change", clearReview);
  }

  async function runSend(plan: SendPlan): Promise<void> {
    const active = wallet;
    const mine = own;
    if (!active || !mine) return;
    const { commitment, state, to, sending, total } = plan;
    send.disabled = true;
    receipt.replaceChildren();
    sendFeedback.textContent = "Sealing outputs…";
    delete sendFeedback.dataset.tone;
    try {
      const outputs: SealedOutput[] = [
        sealedOutput(
          active.seal_note(
            JSON.stringify({
              address: to,
              counter: randomCounter(),
              amount: sending.toString(),
              rho: randomHex(32),
              asset: state.note.asset,
            }),
          ),
        ),
      ];
      const change = total - sending;
      if (change > 0n) {
        outputs.push(
          sealedOutput(
            active.seal_note(
              JSON.stringify({
                address: mine,
                counter: randomCounter(),
                amount: change.toString(),
                rho: randomHex(32),
                asset: state.note.asset,
              }),
            ),
          ),
        );
      }

      sendFeedback.textContent = "Drafting the block…";
      const draft = await draftBlock(
        outputs.map((output) => output.commitment),
        [state.note.nullifier],
      );
      sendFeedback.textContent = "Submitting…";
      const blockId = await submitBlock(draft.block);
      sendFeedback.textContent = `Sent · block ${shortHex(blockId)} at height ${draft.height}`;
      sendFeedback.dataset.tone = "ok";
      receipt.append(outputsView(outputs, change, state.note.asset, amountNumber));
      noteActivity({
        kind: "send",
        at: Date.now(),
        asset: state.note.asset,
        amount: sending.toString(),
        commitment,
        counterparty: JSON.stringify(to),
        block: blockId,
        height: draft.height,
      });

      notes = removeNote(notes, commitment);
      opened.delete(commitment);
      store.untrack(commitment);
      syncHoldings();
      if (change > 0n) {
        const changeOutput = outputs[1];
        notes = addNote(notes, {
          commitment: changeOutput.commitment,
          sealed: { envelope: changeOutput.envelope, payload: changeOutput.payload },
        });
      }
      const failure = persist();
      if (failure) {
        sendFeedback.textContent = `${failure} Copy the change note from the receipt now.`;
        sendFeedback.dataset.tone = "error";
      }
      render();
      clearReview();
      for (const output of outputs) store.track(output.commitment);
      if (change > 0n) {
        const storedChange = notes.find((entry) => entry.commitment === outputs[1].commitment);
        if (storedChange) await openStored(storedChange);
      }
    } catch (error) {
      sendFeedback.textContent = rpcDetail(error);
      sendFeedback.dataset.tone = "error";
    } finally {
      render();
    }
  }

  // The session is the one unlock every screen shares; a lock empties it.
  cleanups.push(
    subscribeSession((session) => {
      wallet = session?.mode === "full" ? session.wallet : null;
      watch = session?.mode === "watch" ? session.wallet : null;
      own = session?.address ?? null;
      if (!session) {
        opened.clear();
        clearHoldings();
        myHandle = null;
        generation += 1;
      }
      render();
      if (session) loadIdentity();
    }),
  );
  const existing = walletSession();
  if (existing) {
    wallet = existing.mode === "full" ? existing.wallet : null;
    watch = existing.mode === "watch" ? existing.wallet : null;
    own = existing.address;
    generation += 1;
    for (const note of [...notes]) void openStored(note);
    loadIdentity();
  }
  cleanups.push(store.subscribe(renderNotes));
  void loadRegistry().then(render);
  render();

  function pickHandle(entry: HandleEntry | null): void {
    if (!entry) return;
    // The fields changed programmatically: a review card built from the old
    // values must not stay confirmable.
    clearReview();
    toView.value = entry.address.view_pk;
    toSpend.value = entry.address.spend_pk;
    sendFeedback.textContent = `Sending to @${entry.handle}.`;
    delete sendFeedback.dataset.tone;
  }

  const handleSearchBox = handleSearch(pickHandle);

  // Fills the amount from the selected note: a prefilled guess could exceed it.
  const maxAmount = el("button", { class: "button ghost", type: "button" }, "Max");
  maxAmount.addEventListener("click", () => {
    const state = opened.get(noteSelect.value);
    if (state?.kind !== "held") {
      sendFeedback.textContent = "Pick an on-chain note first.";
      sendFeedback.dataset.tone = "error";
      return;
    }
    amount.value = state.note.amount;
    clearReview();
  });

  sendCard = el(
    "section",
    { class: "card form" },
    el("h2", {}, "Send"),
    el(
      "p",
      { class: "card-note" },
      "Move an amount from one note to someone else. The rest comes back to you as change.",
    ),
    handleSearchBox,
    el("label", { class: "field" }, el("span", {}, "Note"), noteSelect),
    el("label", { class: "field" }, el("span", {}, "Paste a signed card"), cardInput),
    el("div", { class: "actions" }, useCard),
    el(
      "div",
      { class: "form-row" },
      el("label", { class: "field" }, el("span", {}, "Recipient view key"), toView),
      el("label", { class: "field" }, el("span", {}, "Recipient spend key"), toSpend),
    ),
    el(
      "div",
      { class: "form-row" },
      el("label", { class: "field" }, el("span", {}, "Amount (base units)"), amount),
    ),
    el("div", { class: "actions" }, maxAmount, send),
    sendFeedback,
    receipt,
    reviewSlot,
  );

  directory = directoryBrowser(pickHandle, { autoLoad: false });
  peopleCard = directory.element;
  // `render` already ran before this card existed; a watch has no Send form
  // for a pick to fill, and a locked wallet shows only its unlock card.
  peopleCard.hidden = wallet === null || watch !== null;

  importCard = el(
    "div",
    {},
    el("h3", {}, "Import a note"),
    el(
      "p",
      { class: "card-note" },
      "Paste the sealed note a sender gave you. It stays in this browser; losing it loses the funds.",
    ),
    importInput,
    el("div", { class: "actions" }, importButton),
  );
  importCard.hidden = watch !== null;

  activityCard = el(
    "section",
    { class: "card form" },
    el("h2", {}, "Activity"),
    el("p", { class: "card-note" }, "Every note this browser holds or watches."),
    notesList,
    importCard,
    notesFeedback,
  );

  // Every card now exists: paint the locked/unlocked visibility (and load the
  // people directory once a full wallet is open). The earlier render ran before
  // the cards were built, so it could not hide them.
  render();

  // Receive first, then what you hold, then Send: the notes list and the
  // activity ledger are the record that follows a payment.
  return [
    sessionSlot,
    receiveSlot,
    holdingsSlot,
    sendCard,
    activityCard,
    activitySlot,
    contactsSlot,
    peopleCard,
  ];
}

function hexField(label: string): HTMLInputElement {
  return el("input", {
    name: label.replaceAll(" ", "-"),
    placeholder: "hex",
    spellcheck: "false",
    autocomplete: "off",
    "aria-label": label,
  });
}

/** A pasted address: strict JSON with two hex KEM keys. */
function pastedAddress(raw: string): Address {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    throw new Error("The address is not JSON.");
  }
  const address = object(parsed, "address");
  exact(address, "address", ["spend_pk", "view_pk"]);
  const key = (value: unknown, path: string): string => {
    const hex = text(value, path).toLowerCase();
    if (!HEX.test(hex)) throw new Error(`Malformed ${path}: expected an even-length hex string.`);
    return hex;
  };
  return {
    view_pk: key(address.view_pk, "address.view_pk"),
    spend_pk: key(address.spend_pk, "address.spend_pk"),
  };
}

function describe(
  state: NoteState | undefined,
  amountOf: (asset: string, raw: string) => string,
): string {
  if (!state) return "locked";
  switch (state.kind) {
    case "opening":
      return "opening…";
    case "held": {
      const amount = amountOf(state.note.asset, state.note.amount);
      return state.onChain ? amount : `${amount} · not on chain`;
    }
    case "watched": {
      const amount = amountOf(state.asset, state.amount);
      return state.onChain ? `${amount} · watch only` : `${amount} · not on chain`;
    }
    case "foreign":
      return "not this wallet";
    case "failed":
      return "unreadable";
  }
}

/** The sealed outputs, so the sender can hand them to the recipients. */
function outputsView(
  outputs: SealedOutput[],
  change: bigint,
  asset: string,
  amountOf: (asset: string, raw: bigint) => string,
): HTMLElement {
  const box = el("div", { class: "notice notice-ok" }, el("strong", {}, "Sealed outputs"));
  for (const [index, output] of outputs.entries()) {
    const label =
      index === 1 && change > 0n ? `change ${amountOf(asset, change)}` : `note ${index + 1}`;
    const payload = JSON.stringify({ envelope: output.envelope, payload: output.payload });
    box.append(
      el(
        "div",
        { class: "note-row" },
        el("span", { class: "grow" }, `${label} · ${shortHex(asset)} · commitment ${shortHex(output.commitment)}`),
        copyControl(payload, `Copy ${label}`),
      ),
    );
  }
  return box;
}

function noteView(
  commitment: string,
  note: NoteView | null,
  track: (commitment: string) => void,
): HTMLElement {
  if (!note) {
    return el(
      "div",
      { class: "notice" },
      el("strong", {}, "Not on chain"),
      el("span", {}, "The node has no note with that commitment."),
    );
  }
  const button = el("button", { class: "button ghost", type: "button" }, "Track");
  button.addEventListener("click", () => {
    track(commitment);
    button.disabled = true;
    button.textContent = "Tracked";
  });
  return el(
    "div",
    { class: "notice notice-ok" },
    el("strong", {}, `Index ${note.index}`),
    el("code", {}, shortHex(note.commitment)),
    button,
  );
}

function readTracked(): string[] {
  try {
    const raw: unknown = JSON.parse(
      custodyValue("tracked") ?? localStorage.getItem(STORE_KEY) ?? "[]",
    );
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((entry): entry is string => typeof entry === "string" && COMMITMENT.test(entry))
      .slice(-MAX_TRACKED);
  } catch {
    return [];
  }
}
