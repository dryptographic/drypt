import { shortHex } from "../format";
import { fetchStatus, submitBlock, type Status } from "../rpc";
import { el, message, problem, screenHead, spinner } from "../ui";

const REFRESH_MS = 5_000;

export function mountCloud(root: HTMLElement): () => void {
  const statusSlot = el("div", { class: "slot", "aria-live": "polite" });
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
      statusSlot.replaceChildren(statusView(await fetchStatus()));
    } catch (error) {
      statusSlot.replaceChildren(problem("Node unreachable", message(error), () => void load()));
    }
  }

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
    form,
  );

  void load();
  const timer = window.setInterval(() => {
    if (!document.hidden) void load();
  }, REFRESH_MS);
  return () => window.clearInterval(timer);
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
