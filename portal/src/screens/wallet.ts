import { shortHex } from "../format";
import { count, exact, object, text, wad } from "../json.ts";
import { draftBlock, fetchNote, submitBlock, type NoteView } from "../rpc";
import { el, message, problem, screenHead, spinner } from "../ui";
import { loadWasmWallet, type WasmWallet } from "../wasm";

const STORE_KEY = "drypt.tracked";
const COMMITMENT = /^[0-9a-fA-F]{64}$/;
const HEX = /^([0-9a-fA-F]{2})+$/;
const ZERO_POLICY = "00".repeat(32);

type Address = { view_pk: string; spend_pk: string };
type OpenedNote = { amount: string; commitment: string; nullifier: string };
type SealedOutput = {
  envelope: { view_ct: string; spend_ct: string; counter: number };
  payload: string;
  commitment: string;
};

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

  const list = el("ul", { class: "notes" });
  let tracked = readTracked();
  const requestTokens = new Map<string, number>();

  function persist(): void {
    localStorage.setItem(STORE_KEY, JSON.stringify(tracked));
  }

  function track(commitment: string): void {
    const normalized = commitment.toLowerCase();
    if (tracked.includes(normalized)) return;
    tracked = [...tracked, normalized];
    persist();
    renderTracked();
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

  function renderTracked(): void {
    list.replaceChildren();
    if (tracked.length === 0) {
      list.append(
        el("li", {}, el("div", { class: "empty" }, "No notes tracked yet. Paste a commitment above.")),
      );
      return;
    }
    for (const commitment of tracked) {
      const status = el("span", { class: "note-status" }, "checking…");
      const remove = el(
        "button",
        { class: "copy", type: "button", "aria-label": `Stop tracking ${shortHex(commitment)}` },
        "remove",
      );
      remove.addEventListener("click", () => {
        tracked = tracked.filter((entry) => entry !== commitment);
        persist();
        renderTracked();
      });
      list.append(
        el(
          "li",
          { class: "note-row" },
          el("code", { title: commitment }, shortHex(commitment)),
          el("span", { class: "grow" }),
          status,
          remove,
        ),
      );
      void check(commitment, status);
    }
  }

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
    spendCard(track),
    el(
      "section",
      { class: "card" },
      el("h2", {}, "Tracked"),
      el("p", { class: "card-note" }, "Kept in this browser only."),
      list,
    ),
  );

  renderTracked();
  return () => undefined;
}

/**
 * Unlocks a wallet from a phrase and spends one of its notes: open the input,
 * prove it is on chain, seal the recipient's output plus change back to the
 * wallet, then draft and submit the block.
 */
function spendCard(track: (commitment: string) => void): HTMLElement {
  const phrase = el("input", {
    name: "phrase",
    type: "password",
    spellcheck: "false",
    autocomplete: "off",
    placeholder: "recovery phrase",
    "aria-label": "Recovery phrase",
  });
  const unlock = el("button", { class: "button", type: "button" }, "Unlock");
  const addressSlot = el("div", { class: "slot", "aria-live": "polite" });
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });
  const receipt = el("div", { class: "slot", "aria-live": "polite" });

  const inputView = hexField("view ct");
  const inputSpend = hexField("spend ct");
  const inputCounter = el("input", { name: "counter", value: "0", inputmode: "numeric", "aria-label": "Counter" });
  const inputPayload = hexField("payload");
  const toView = hexField("recipient view key");
  const toSpend = hexField("recipient spend key");
  const amount = el("input", { name: "amount", value: "100", inputmode: "numeric", "aria-label": "Amount in drops" });

  const send = el("button", { class: "button", type: "button" }, "Send");
  send.disabled = true;

  let wallet: WasmWallet | null = null;
  let own: Address | null = null;

  unlock.addEventListener("click", () => {
    if (!phrase.value.trim()) {
      feedback.textContent = "Enter your recovery phrase.";
      feedback.dataset.tone = "error";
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
        addressSlot.replaceChildren(addressView(own));
        send.disabled = false;
        phrase.value = "";
        feedback.textContent = "Unlocked. The phrase stays in this page.";
        feedback.dataset.tone = "ok";
      })
      .finally(() => {
        unlock.disabled = false;
      });
  });

  send.addEventListener("click", () => {
    if (!wallet || !own) return;
    void runSend();
  });

  async function runSend(): Promise<void> {
    if (!wallet || !own) return;
    const viewCt = inputView.value.trim();
    const spendCt = inputSpend.value.trim();
    const payload = inputPayload.value.trim();
    const counter = Number(inputCounter.value.trim());
    if (!/^(0|[1-9][0-9]*)$/.test(inputCounter.value.trim())) {
      feedback.textContent = "The counter is the note's unsigned integer.";
      feedback.dataset.tone = "error";
      return;
    }
    const to = { view_pk: toView.value.trim(), spend_pk: toSpend.value.trim() };
    if (!HEX.test(viewCt) || !HEX.test(spendCt) || !HEX.test(payload)) {
      feedback.textContent = "The sealed note is hex: view ct, spend ct and payload.";
      feedback.dataset.tone = "error";
      return;
    }
    if (!HEX.test(to.view_pk) || !HEX.test(to.spend_pk)) {
      feedback.textContent = "The recipient address is hex: a view key and a spend key.";
      feedback.dataset.tone = "error";
      return;
    }
    if (!Number.isSafeInteger(counter) || counter < 0) {
      feedback.textContent = "The counter is the note's unsigned integer.";
      feedback.dataset.tone = "error";
      return;
    }
    if (!/^(0|[1-9][0-9]*)$/.test(amount.value.trim())) {
      feedback.textContent = "The amount is a whole number of drops.";
      feedback.dataset.tone = "error";
      return;
    }

    const sending = BigInt(amount.value.trim());
    send.disabled = true;
    receipt.replaceChildren();
    feedback.textContent = "Opening your note…";
    delete feedback.dataset.tone;
    try {
      const note = openedNote(
        wallet.open_note(
          JSON.stringify({ envelope: { view_ct: viewCt, spend_ct: spendCt, counter }, payload }),
        ),
      );
      const onChain = await fetchNote(note.commitment);
      if (!onChain) throw new Error("That note is not on chain under this wallet's key.");
      const total = BigInt(note.amount);
      if (sending === 0n) throw new Error("The amount is zero.");
      if (sending > total) throw new Error("The amount exceeds the note.");

      feedback.textContent = "Sealing outputs…";
      const outputs: SealedOutput[] = [
        sealedOutput(
          wallet.seal_note(
            JSON.stringify({
              address: to,
              counter: randomCounter(),
              amount: sending.toString(),
              rho: randomHex(32),
              policy: ZERO_POLICY,
            }),
          ),
        ),
      ];
      const change = total - sending;
      if (change > 0n) {
        outputs.push(
          sealedOutput(
            wallet.seal_note(
              JSON.stringify({
                address: own,
                counter: randomCounter(),
                amount: change.toString(),
                rho: randomHex(32),
                policy: ZERO_POLICY,
              }),
            ),
          ),
        );
      }

      feedback.textContent = "Drafting the block…";
      const draft = await draftBlock(
        outputs.map((output) => output.commitment),
        [note.nullifier],
      );
      feedback.textContent = "Submitting…";
      const blockId = await submitBlock(draft.block);
      feedback.textContent = `Sent · block ${shortHex(blockId)} at height ${draft.height}`;
      feedback.dataset.tone = "ok";
      receipt.append(outputsView(outputs, change));
      for (const output of outputs) track(output.commitment);
    } catch (error) {
      feedback.textContent = message(error);
      feedback.dataset.tone = "error";
    } finally {
      send.disabled = false;
    }
  }

  return el(
    "section",
    { class: "card form" },
    el("h2", {}, "Spend"),
    el(
      "p",
      { class: "card-note" },
      "Your phrase derives the keys in this page; the node only sees commitments and nullifiers.",
    ),
    el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Recovery phrase"), phrase)),
    el("div", { class: "actions" }, unlock),
    addressSlot,
    el("h3", {}, "Your note"),
    el(
      "div",
      { class: "form-row" },
      el("label", { class: "field" }, el("span", {}, "View ct"), inputView),
      el("label", { class: "field" }, el("span", {}, "Spend ct"), inputSpend),
    ),
    el(
      "div",
      { class: "form-row" },
      el("label", { class: "field" }, el("span", {}, "Counter"), inputCounter),
      el("label", { class: "field" }, el("span", {}, "Payload"), inputPayload),
    ),
    el("h3", {}, "Send to"),
    el(
      "div",
      { class: "form-row" },
      el("label", { class: "field" }, el("span", {}, "View key"), toView),
      el("label", { class: "field" }, el("span", {}, "Spend key"), toSpend),
    ),
    el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Amount (drops)"), amount)),
    el("div", { class: "actions" }, send),
    feedback,
    receipt,
  );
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

function randomHex(bytes: number): string {
  const buffer = crypto.getRandomValues(new Uint8Array(bytes));
  return [...buffer].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

function randomCounter(): number {
  return crypto.getRandomValues(new Uint32Array(1))[0];
}

/** Unwraps one wallet answer, turning its `error` field into an exception. */
function answer(raw: string): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    throw new Error("The wallet sent a malformed answer.");
  }
  const value = object(parsed, "wallet answer");
  if ("error" in value) {
    exact(value, "wallet answer", ["error"]);
    throw new Error(text(value.error, "wallet error"));
  }
  return value;
}

function addressOf(raw: string): Address {
  const value = answer(raw);
  exact(value, "address", ["view_pk", "spend_pk"]);
  return {
    view_pk: text(value.view_pk, "address.view_pk"),
    spend_pk: text(value.spend_pk, "address.spend_pk"),
  };
}

function openedNote(raw: string): OpenedNote {
  const value = answer(raw);
  exact(value, "note answer", ["note"]);
  const note = object(value.note, "note");
  exact(note, "note", ["amount", "rho", "policy", "owner", "commitment", "nullifier"]);
  return {
    amount: wad(note.amount, "note.amount"),
    commitment: text(note.commitment, "note.commitment"),
    nullifier: text(note.nullifier, "note.nullifier"),
  };
}

function sealedOutput(raw: string): SealedOutput {
  const value = answer(raw);
  exact(value, "output answer", ["output"]);
  const output = object(value.output, "output");
  exact(output, "output", ["envelope", "payload", "commitment"]);
  const envelope = object(output.envelope, "output.envelope");
  exact(envelope, "output.envelope", ["view_ct", "spend_ct", "counter"]);
  return {
    envelope: {
      view_ct: text(envelope.view_ct, "output.envelope.view_ct"),
      spend_ct: text(envelope.spend_ct, "output.envelope.spend_ct"),
      counter: count(envelope.counter, "output.envelope.counter"),
    },
    payload: text(output.payload, "output.payload"),
    commitment: text(output.commitment, "output.commitment"),
  };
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
        el("dd", {}, el("code", { title: value }, shortHex(value)), copyButton(value)),
      ),
    );
  }
  return el("div", { class: "notice notice-ok" }, el("strong", {}, "Address"), stats);
}

/** The sealed outputs, so the sender can hand them to the recipients. */
function outputsView(outputs: SealedOutput[], change: bigint): HTMLElement {
  const box = el("div", { class: "notice notice-ok" }, el("strong", {}, "Sealed outputs"));
  for (const [index, output] of outputs.entries()) {
    const label = index === 1 && change > 0n ? `change ${change} drops` : `note ${index + 1}`;
    const payload = JSON.stringify({ envelope: output.envelope, payload: output.payload });
    box.append(
      el(
        "div",
        { class: "note-row" },
        el("span", { class: "grow" }, `${label} · commitment ${shortHex(output.commitment)}`),
        copyButton(payload),
      ),
    );
  }
  return box;
}

function copyButton(value: string): HTMLElement {
  const button = el("button", { class: "copy", type: "button", "aria-label": "Copy" }, "copy");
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
    const raw: unknown = JSON.parse(localStorage.getItem(STORE_KEY) ?? "[]");
    if (!Array.isArray(raw)) return [];
    return raw.filter((entry): entry is string => typeof entry === "string" && COMMITMENT.test(entry));
  } catch {
    return [];
  }
}
