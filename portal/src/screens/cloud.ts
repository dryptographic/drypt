import { shortHex } from "../format";
import {
  fetchBlock,
  fetchBlocks,
  fetchNote,
  fetchNullifier,
  fetchStatus,
  submitBlock,
  type BlockView,
  type BlockWindow,
  type Status,
} from "../rpc";
import { el, message, problem, screenHead, spinner } from "../ui";

const REFRESH_MS = 5_000;
/** How many blocks the chain card shows at once. */
const CHAIN_WINDOW = 10;

export function mountCloud(root: HTMLElement): () => void {
  const statusSlot = el("div", { class: "slot", "aria-live": "polite" });
  const chainSlot = el("div", { class: "slot", "aria-live": "polite" });
  const detailSlot = el("div", { class: "slot" });
  const refresh = el("button", { class: "button ghost", type: "button" }, "Refresh");

  const block = el("textarea", {
    name: "block",
    rows: "3",
    spellcheck: "false",
    placeholder: "hex-encoded block",
    "aria-label": "Encoded block",
  });
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });
  const submit = el("button", { class: "button", type: "submit" }, "Submit block");
  const form = el(
    "form",
    { class: "card form" },
    el("h2", {}, "Submit a block"),
    el(
      "p",
      { class: "card-note" },
      "Blocks arrive hex-encoded and apply transactionally: a rejected block changes nothing.",
    ),
    block,
    el("div", { class: "actions" }, submit),
    feedback,
  );

  async function load(): Promise<void> {
    statusSlot.replaceChildren(spinner("Reading chain status…"));
    try {
      const status = await fetchStatus();
      statusSlot.replaceChildren(statusView(status));
      await loadChain(status.height);
    } catch (error) {
      statusSlot.replaceChildren(problem("Node unreachable", message(error), () => void load()));
      chainSlot.replaceChildren();
    }
  }

  async function loadChain(tip: number): Promise<void> {
    if (tip === 0) {
      chainSlot.replaceChildren(
        el(
          "article",
          { class: "card" },
          el("h2", {}, "Chain"),
          el("p", { class: "empty" }, "No blocks yet: the chain is at genesis."),
        ),
      );
      return;
    }
    const from = Math.max(1, tip - CHAIN_WINDOW + 1);
    chainSlot.replaceChildren(spinner("Reading blocks…"));
    try {
      chainSlot.replaceChildren(chainView(await fetchBlocks(from, CHAIN_WINDOW)));
    } catch (error) {
      chainSlot.replaceChildren(problem("Blocks unavailable", message(error), () => void load()));
    }
  }

  function chainView(chain: BlockWindow): HTMLElement {
    const rows = [...chain.blocks].reverse().map((head) => {
      const id = el("button", { class: "chain-id", type: "button", title: head.id }, shortHex(head.id));
      id.addEventListener("click", () => void inspect(head.height));
      return el(
        "li",
        { class: "chain-row" },
        el("span", { class: "chain-height" }, `#${head.height}`),
        id,
        el("span", { class: "chain-count" }, plural(head.notes, "note")),
        el("span", { class: "chain-count" }, plural(head.nullifiers, "nullifier")),
      );
    });
    return el(
      "article",
      { class: "card" },
      el("h2", {}, "Chain"),
      el(
        "p",
        { class: "card-note" },
        `Heights ${chain.from}–${chain.tip}, newest first. Select a block to inspect it.`,
      ),
      el("ul", { class: "chain-list" }, ...rows),
    );
  }

  async function inspect(height: number): Promise<void> {
    detailSlot.replaceChildren(spinner(`Reading block ${height}…`));
    try {
      const block = await fetchBlock(height);
      detailSlot.replaceChildren(
        block
          ? blockView(block)
          : el("article", { class: "card" }, el("p", { class: "empty" }, `No block at height ${height}.`)),
      );
    } catch (error) {
      detailSlot.replaceChildren(problem("Block unavailable", message(error)));
    }
  }

  function blockView(block: BlockView): HTMLElement {
    return el(
      "article",
      { class: "card" },
      el("h2", {}, `Block #${block.height}`),
      rootRow("block id", block.id),
      rootRow("prev", block.prev),
      rootRow("notes root", block.notes_root),
      rootRow("nullifier root", block.nullifier_root),
      el("h3", {}, `Notes · ${block.notes.length}`),
      cargo(block.notes, "No notes in this block."),
      el("h3", {}, `Nullifiers · ${block.nullifiers.length}`),
      cargo(block.nullifiers, "No nullifiers in this block."),
    );
  }

  function cargo(values: string[], empty: string): HTMLElement {
    if (values.length === 0) return el("p", { class: "empty" }, empty);
    return el(
      "ul",
      { class: "cargo" },
      ...values.map((value) => el("li", {}, el("code", { title: value }, shortHex(value)))),
    );
  }

  function lookupRow(
    label: string,
    action: string,
    run: (raw: string) => Promise<string>,
  ): HTMLElement {
    const input = el("input", {
      name: label,
      placeholder: "64 hex characters",
      "aria-label": label,
      spellcheck: "false",
    });
    const rowFeedback = el("p", { class: "feedback", "aria-live": "polite" });
    const button = el("button", { class: "button ghost", type: "button" }, action);
    button.addEventListener("click", () => {
      const raw = input.value.trim().toLowerCase();
      if (!/^[0-9a-f]{64}$/.test(raw)) {
        rowFeedback.textContent = "Expected 32 bytes of hex (64 characters).";
        rowFeedback.dataset.tone = "error";
        return;
      }
      button.disabled = true;
      rowFeedback.textContent = "Looking up…";
      delete rowFeedback.dataset.tone;
      run(raw)
        .then((answer) => {
          rowFeedback.textContent = answer;
          rowFeedback.dataset.tone = "ok";
        })
        .catch((error: unknown) => {
          rowFeedback.textContent = message(error);
          rowFeedback.dataset.tone = "error";
        })
        .finally(() => {
          button.disabled = false;
        });
    });
    return el(
      "div",
      { class: "lookup-block" },
      el("label", { class: "field" }, el("span", {}, label), el("div", { class: "lookup" }, input, button)),
      rowFeedback,
    );
  }

  const lookups = el(
    "article",
    { class: "card form" },
    el("h2", {}, "Chain lookups"),
    el(
      "p",
      { class: "card-note" },
      "A commitment answers with its leaf index; a nullifier answers spent or unspent. The node never links the two.",
    ),
    lookupRow("commitment", "Find note", async (raw) => {
      const note = await fetchNote(raw);
      return note
        ? `Note ${shortHex(note.commitment)} · leaf index ${note.index}.`
        : "No note with that commitment on this node.";
    }),
    lookupRow("nullifier", "Check status", async (raw) => {
      const view = await fetchNullifier(raw);
      return view.spent
        ? "Spent: this nullifier is in the chain's spent set."
        : "Unspent: no block has carried this nullifier.";
    }),
  );

  refresh.addEventListener("click", () => void load());
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const raw = block.value.trim();
    if (!/^([0-9a-fA-F]{2})+$/.test(raw)) {
      feedback.textContent = "A block is hex, two digits per byte.";
      feedback.dataset.tone = "error";
      return;
    }
    submit.disabled = true;
    feedback.textContent = "Submitting…";
    delete feedback.dataset.tone;
    submitBlock(raw)
      .then((id) => {
        feedback.textContent = `Accepted · block ${shortHex(id)}`;
        feedback.dataset.tone = "ok";
        block.value = "";
        void load();
      })
      .catch((error: unknown) => {
        feedback.textContent = message(error);
        feedback.dataset.tone = "error";
      })
      .finally(() => {
        submit.disabled = false;
      });
  });

  root.append(
    screenHead("Cloud", "The node, live", "Chain state and block submission over the drypt-rpc contract."),
    el("div", { class: "card-actions" }, refresh),
    statusSlot,
    chainSlot,
    detailSlot,
    lookups,
    form,
  );

  void load();
  const timer = window.setInterval(() => {
    if (!document.hidden) void load();
  }, REFRESH_MS);
  return () => window.clearInterval(timer);
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

function statusView(status: Status): HTMLElement {
  const stats = el("dl", { class: "stats" });
  for (const [label, value] of [
    ["notes", String(status.notes)],
    ["protocol", status.protocol],
    ["version", status.version],
  ]) {
    stats.append(el("div", { class: "pair" }, el("dt", {}, label), el("dd", {}, value)));
  }

  const roots = el("div", { class: "roots" });
  for (const [label, value] of [
    ["notes root", status.notes_root],
    ["nullifier root", status.nullifier_root],
    ["tip", status.tip],
  ]) {
    roots.append(rootRow(label, value));
  }

  return el(
    "article",
    { class: "card status-card" },
    el(
      "header",
      { class: "status-head" },
      el(
        "div",
        {},
        el("p", { class: "eyebrow" }, "height"),
        el("p", { class: "hero-number" }, String(status.height)),
      ),
    ),
    stats,
    roots,
  );
}

function rootRow(label: string, value: string): HTMLElement {
  const copy = el("button", { class: "copy", type: "button", "aria-label": `Copy ${label}` }, "copy");
  copy.addEventListener("click", () => {
    navigator.clipboard
      .writeText(value)
      .then(() => {
        copy.textContent = "copied";
        window.setTimeout(() => {
          copy.textContent = "copy";
        }, 1_200);
      })
      .catch(() => {
        copy.textContent = "n/a";
      });
  });
  return el(
    "div",
    { class: "root" },
    el("span", { class: "root-label" }, label),
    el("code", { title: value }, shortHex(value)),
    copy,
  );
}
