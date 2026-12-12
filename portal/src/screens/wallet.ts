import { shortHex } from "../format";
import {
  addressOf,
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
import { custodyValue, setCustodyValue } from "../custody.ts";
import { draftBlock, fetchNote, submitBlock, type NoteView } from "../rpc";
import { arm, el, message, problem, screenHead, spinner } from "../ui";
import { loadWasmWallet, type WasmWallet } from "../wasm";

const STORE_KEY = "drypt.tracked";
const COMMITMENT = /^[0-9a-fA-F]{64}$/;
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
  | { kind: "foreign" }
  | { kind: "failed"; detail: string };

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
    tracked = [...tracked, normalized];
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
      status.textContent = message(error);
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
      .catch((error: unknown) =>
        result.replaceChildren(problem("Lookup failed", message(error))),
      )
      .finally(() => {
        lookup.disabled = false;
      });
  });

  root.append(
    screenHead(
      "Wallet",
      "Your notes, privately",
      "The node indexes commitments, never owners. Only you can link a note to yourself.",
    ),
    el(
      "section",
      { class: "card" },
      el("h2", {}, "Find a note"),
      el(
        "p",
        { class: "card-note" },
        "Spend status is private: the node only knows the commitment and its index.",
      ),
      form,
      result,
    ),
    ...walletCards(store, check, cleanups),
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
  const addressSlot = el("div", { class: "slot", "aria-live": "polite" });
  const keyFeedback = el("p", { class: "feedback", "aria-live": "polite" });

  const balance = el(
    "p",
    { class: "card-note", "aria-live": "polite" },
    "Locked. Unlock your wallet to see amounts.",
  );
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
  const toView = hexField("recipient view key");
  const toSpend = hexField("recipient spend key");
  const amount = el("input", {
    name: "amount",
    value: "100",
    inputmode: "numeric",
    "aria-label": "Amount in drops",
  });
  const send = el("button", { class: "button", type: "button" }, "Send");
  send.disabled = true;
  const sendFeedback = el("p", { class: "feedback", "aria-live": "polite" });
  const receipt = el("div", { class: "slot", "aria-live": "polite" });

  let wallet: WasmWallet | null = null;
  let own: Address | null = null;
  let notes: StoredNote[] = loadNotes();
  const opened = new Map<string, NoteState>();
  /** Bumped on every unlock so an in-flight open cannot cross wallets. */
  let generation = 0;

  // Locking drops the wallet and everything decrypted with it. The listener
  // is removed with the screen, so a detached wallet cannot be re-rendered.
  const onLock = (): void => {
    wallet?.lock?.();
    wallet = null;
    own = null;
    opened.clear();
    generation += 1;
    addressSlot.replaceChildren();
    keyFeedback.textContent = "Locked.";
    delete keyFeedback.dataset.tone;
    render();
  };
  window.addEventListener("drypt:lock", onLock);
  cleanups.push(() => window.removeEventListener("drypt:lock", onLock));

  function persist(): string | null {
    try {
      saveNotes(notes);
      return null;
    } catch (error) {
      return `Could not save notes: ${message(error)}`;
    }
  }

  function render(): void {
    renderNotes();
    renderBalance();
    renderSelect();
    send.disabled = !wallet || notes.length === 0;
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
          el("div", { class: "empty" }, "No notes yet. Import a sealed note from a sender."),
        ),
      );
      return;
    }
    for (const commitment of commitments) {
      const note = stored.get(commitment);
      const state = opened.get(commitment);
      const status = el("span", { class: "note-status" }, note ? describe(state) : "checking…");
      if (state?.kind === "held" && state.onChain) status.dataset.tone = "ok";
      const row = el(
        "li",
        { class: "note-row" },
        el("code", { title: commitment }, shortHex(commitment)),
        el("span", { class: "grow" }),
        status,
      );
      if (note) {
        row.append(
          copyButton(JSON.stringify(note.sealed), "Copy sealed note"),
          removeControl(commitment, state?.kind === "held"),
        );
      } else {
        const remove = el(
          "button",
          { class: "copy", type: "button", "aria-label": `Stop tracking ${shortHex(commitment)}` },
          "remove",
        );
        remove.addEventListener("click", () => store.untrack(commitment));
        row.append(remove);
        void check(commitment, status);
      }
      notesList.append(row);
    }
  }

  function renderBalance(): void {
    if (!wallet) {
      balance.textContent =
        notes.length === 0
          ? "No notes held."
          : `${plural(notes.length, "note")} held · unlock to see amounts.`;
      return;
    }
    const totals = new Map<string, bigint>();
    let onChain = 0;
    for (const note of notes) {
      const state = opened.get(note.commitment);
      if (state?.kind === "held" && state.onChain) {
        const asset = state.note.asset;
        totals.set(asset, (totals.get(asset) ?? 0n) + BigInt(state.note.amount));
        onChain += 1;
      }
    }
    if (notes.length === 0) {
      balance.textContent = "No notes held.";
      return;
    }
    if (onChain === 0) {
      balance.textContent = `${plural(notes.length, "note")} held · none on chain yet.`;
      return;
    }
    const pending = notes.length - onChain;
    const held = [...totals].map(([asset, total]) => `${total} ${unit(asset)}`).join(" · ");
    balance.textContent = `Holding ${held} in ${plural(onChain, "note")}${
      pending > 0 ? ` · ${pending} not on chain` : ""
    }.`;
  }

  function renderSelect(): void {
    const previous = noteSelect.value;
    noteSelect.replaceChildren();
    for (const note of notes) {
      const state = opened.get(note.commitment);
      const label =
        state?.kind === "held"
          ? `${shortHex(note.commitment)} · ${state.note.amount} ${unit(state.note.asset)}`
          : shortHex(note.commitment);
      noteSelect.append(el("option", { value: note.commitment }, label));
    }
    if (notes.some((note) => note.commitment === previous)) noteSelect.value = previous;
  }

  function removeControl(commitment: string, held: boolean): HTMLElement {
    const button = el(
      "button",
      { class: "copy", type: "button", "aria-label": `Forget ${shortHex(commitment)}` },
      "remove",
    );
    const forget = (): void => {
      const previous = notes;
      notes = removeNote(notes, commitment);
      opened.delete(commitment);
      store.untrack(commitment);
      const failure = persist();
      if (failure) {
        notes = previous;
        notesFeedback.textContent = failure;
        notesFeedback.dataset.tone = "error";
      }
      render();
    };
    // A held note is money: the first click only arms, the second removes.
    if (held) arm(button, forget);
    else button.addEventListener("click", forget);
    return button;
  }

  async function openStored(note: StoredNote): Promise<void> {
    const active = wallet;
    if (!active) return;
    const current = opened.get(note.commitment);
    if (current?.kind === "held") return;
    const token = generation;
    opened.set(note.commitment, { kind: "opening" });
    render();
    try {
      const read = openedNote(active.open_note(JSON.stringify(note.sealed)));
      if (read.commitment !== note.commitment) {
        // ML-KEM decapsulation rejects implicitly, so the commitment - not an
        // error - is what proves the note is really addressed to this wallet.
        opened.set(note.commitment, { kind: "foreign" });
      } else {
        const onChain = await fetchNote(note.commitment);
        opened.set(note.commitment, { kind: "held", note: read, onChain: onChain !== null });
      }
    } catch (error) {
      opened.set(note.commitment, { kind: "failed", detail: message(error) });
    }
    if (token === generation) render();
  }

  unlock.addEventListener("click", () => {
    if (!phrase.value.trim()) {
      keyFeedback.textContent = "Enter your recovery phrase.";
      keyFeedback.dataset.tone = "error";
      return;
    }
    unlock.disabled = true;
    addressSlot.replaceChildren(spinner("Deriving your keys…"));
    loadWasmWallet(phrase.value.trim())
      .then((loaded) => {
        if (!loaded) {
          addressSlot.replaceChildren(
            problem(
              "The wallet bundle is unavailable",
              "Build it with `pnpm wasm`; without it the portal keeps the node over HTTP and cannot spend.",
            ),
          );
          return;
        }
        wallet = loaded;
        own = addressOf(loaded.address());
        generation += 1;
        opened.clear();
        addressSlot.replaceChildren(addressView(own));
        phrase.value = "";
        keyFeedback.textContent = "Unlocked. The phrase stays in this page.";
        keyFeedback.dataset.tone = "ok";
        render();
        for (const note of [...notes]) void openStored(note);
      })
      .catch((error: unknown) => {
        addressSlot.replaceChildren(problem("Unlock failed", message(error)));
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
      notesFeedback.textContent = "Unlock your wallet first: opening a note needs your keys.";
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
      importInput.value = "";
      notesFeedback.textContent = already
        ? "Already held · refreshed."
        : `Imported · ${note.amount} ${unit(note.asset)}.`;
      notesFeedback.dataset.tone = "ok";
      store.track(note.commitment);
      render();
    } catch (error) {
      notesFeedback.textContent = message(error);
      notesFeedback.dataset.tone = "error";
    } finally {
      importButton.disabled = false;
    }
  }

  send.addEventListener("click", () => {
    void runSend();
  });

  async function runSend(): Promise<void> {
    const active = wallet;
    const mine = own;
    if (!active || !mine) return;
    const commitment = noteSelect.value;
    const state = opened.get(commitment);
    if (state?.kind !== "held" || !state.onChain) {
      sendFeedback.textContent = "Pick a note that is on chain.";
      sendFeedback.dataset.tone = "error";
      return;
    }
    const to = { view_pk: toView.value.trim(), spend_pk: toSpend.value.trim() };
    if (!HEX.test(to.view_pk) || !HEX.test(to.spend_pk)) {
      sendFeedback.textContent = "The recipient address is hex: a view key and a spend key.";
      sendFeedback.dataset.tone = "error";
      return;
    }
    if (!/^(0|[1-9][0-9]*)$/.test(amount.value.trim())) {
      sendFeedback.textContent = "The amount is a whole number of drops.";
      sendFeedback.dataset.tone = "error";
      return;
    }
    const sending = BigInt(amount.value.trim());
    const total = BigInt(state.note.amount);
    if (sending === 0n) {
      sendFeedback.textContent = "The amount is zero.";
      sendFeedback.dataset.tone = "error";
      return;
    }
    if (sending > total) {
      sendFeedback.textContent = "The amount exceeds the note.";
      sendFeedback.dataset.tone = "error";
      return;
    }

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
      receipt.append(outputsView(outputs, change, state.note.asset));

      notes = removeNote(notes, commitment);
      opened.delete(commitment);
      store.untrack(commitment);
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
      for (const output of outputs) store.track(output.commitment);
      if (change > 0n) {
        const storedChange = notes.find((entry) => entry.commitment === outputs[1].commitment);
        if (storedChange) await openStored(storedChange);
      }
    } catch (error) {
      sendFeedback.textContent = message(error);
      sendFeedback.dataset.tone = "error";
    } finally {
      render();
    }
  }

  cleanups.push(store.subscribe(renderNotes));
  render();

  return [
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Your wallet"),
      el(
        "p",
        { class: "card-note" },
        "Your phrase derives the keys in this page; the node only sees commitments and nullifiers.",
      ),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Recovery phrase"), phraseForm),
      ),
      el("div", { class: "actions" }, unlock),
      addressSlot,
      keyFeedback,
    ),
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Notes"),
      balance,
      notesList,
      el("h3", {}, "Import"),
      el(
        "p",
        { class: "card-note" },
        "Paste the sealed note a sender gave you. It stays in this browser; losing it loses the funds.",
      ),
      importInput,
      el("div", { class: "actions" }, importButton),
      notesFeedback,
    ),
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Send"),
      el("label", { class: "field" }, el("span", {}, "Note"), noteSelect),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Recipient view key"), toView),
        el("label", { class: "field" }, el("span", {}, "Recipient spend key"), toSpend),
      ),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Amount (drops)"), amount),
      ),
      el("div", { class: "actions" }, send),
      sendFeedback,
      receipt,
    ),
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

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** The native unit reads as drops; any other asset as its short id. */
function unit(asset: string): string {
  return asset === NATIVE_ASSET ? "drops" : shortHex(asset);
}

function describe(state: NoteState | undefined): string {
  if (!state) return "locked";
  switch (state.kind) {
    case "opening":
      return "opening…";
    case "held": {
      const amount = `${state.note.amount} ${unit(state.note.asset)}`;
      return state.onChain ? amount : `${amount} · not on chain`;
    }
    case "foreign":
      return "not this wallet";
    case "failed":
      return "unreadable";
  }
}

function addressView(address: Address): HTMLElement {
  const stats = el("dl", { class: "stats" });
  for (const [label, value] of [
    ["view key", address.view_pk],
    ["spend key", address.spend_pk],
  ]) {
    stats.append(
      el(
        "div",
        { class: "pair" },
        el("dt", {}, label),
        el("dd", {}, el("code", { title: value }, shortHex(value)), copyButton(value, `Copy ${label}`)),
      ),
    );
  }
  return el(
    "div",
    { class: "notice notice-ok" },
    el("strong", {}, "Receive"),
    el("span", {}, "Hand these keys to a sender; they return the sealed note JSON to import."),
    stats,
  );
}

/** The sealed outputs, so the sender can hand them to the recipients. */
function outputsView(outputs: SealedOutput[], change: bigint, asset: string): HTMLElement {
  const box = el("div", { class: "notice notice-ok" }, el("strong", {}, "Sealed outputs"));
  for (const [index, output] of outputs.entries()) {
    const label = index === 1 && change > 0n ? `change ${change} ${unit(asset)}` : `note ${index + 1}`;
    const payload = JSON.stringify({ envelope: output.envelope, payload: output.payload });
    box.append(
      el(
        "div",
        { class: "note-row" },
        el("span", { class: "grow" }, `${label} · commitment ${shortHex(output.commitment)}`),
        copyButton(payload, `Copy ${label}`),
      ),
    );
  }
  return box;
}

function copyButton(value: string, label = "Copy"): HTMLElement {
  const button = el("button", { class: "copy", type: "button", "aria-label": label }, "copy");
  button.addEventListener("click", () => {
    navigator.clipboard
      .writeText(value)
      .then(() => {
        button.textContent = "copied";
        window.setTimeout(() => {
          button.textContent = "copy";
        }, 1_200);
      })
      .catch(() => {
        button.textContent = "n/a";
      });
  });
  return button;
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
    return raw.filter((entry): entry is string => typeof entry === "string" && COMMITMENT.test(entry));
  } catch {
    return [];
  }
}
