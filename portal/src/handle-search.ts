/**
 * The @handle search: one input and the signed directory's answer.
 *
 * Shared by the Wallet (send to someone) and the Market (find a counterparty)
 * so a handle means the same thing everywhere. It only resolves a name to an
 * address; what the caller does with it is up to the screen.
 */

import { directory, type HandleEntry } from "./rpc.ts";
import { el, message } from "./ui.ts";

/**
 * Builds the search control. `onFound` runs for a resolved entry and with
 * `null` when the lookup failed or found nobody.
 */
export function handleSearch(
  onFound: (entry: HandleEntry | null) => void,
  placeholder = "@name",
): HTMLElement {
  const input = el("input", {
    name: "handle",
    placeholder,
    autocomplete: "off",
    spellcheck: "false",
    "aria-label": "Find a handle",
  });
  const button = el("button", { class: "button ghost", type: "button" }, "Find");
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });

  const run = async (): Promise<void> => {
    const handle = input.value.trim();
    if (!handle) {
      feedback.textContent = "Type a handle, like @alice.";
      delete feedback.dataset.tone;
      return;
    }
    button.disabled = true;
    feedback.textContent = "Asking the directory…";
    delete feedback.dataset.tone;
    try {
      const state = await directory({ action: "lookup", handle });
      if (state.error) throw new Error(state.error);
      onFound(state.entry);
      feedback.textContent = state.entry
        ? `@${state.entry.handle} · ${state.entry.address.view_pk.slice(0, 12)}…`
        : (state.event ?? `No one has claimed ${handle}.`);
      if (state.entry) feedback.dataset.tone = "ok";
    } catch (error) {
      onFound(null);
      feedback.textContent = message(error);
      feedback.dataset.tone = "error";
    } finally {
      button.disabled = false;
    }
  };

  button.addEventListener("click", () => void run());
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      void run();
    }
  });

  return el(
    "div",
    { class: "handle-search" },
    el(
      "div",
      { class: "form-row" },
      el("label", { class: "field" }, el("span", {}, "Find someone"), input),
      button,
    ),
    feedback,
  );
}
