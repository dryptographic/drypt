/**
 * The people directory: every @handle this node knows, filtered as you type.
 *
 * The Wallet's exact lookup answers "who is @alice"; this answers "who is
 * here at all". A name is public node state, so the list is honest about it,
 * and picking a row only fills the Send form: the address shown beside each
 * name is what the sender verifies before paying it.
 */

import { filterHandles } from "./directory-filter.ts";
import { shortHex } from "./format.ts";
import { directory, type HandleEntry } from "./rpc.ts";
import { el, message } from "./ui.ts";

export type DirectoryBrowser = {
  /** The directory card. */
  element: HTMLElement;
  /** Asks the node for the directory now; the Refresh button calls it too. */
  load: () => Promise<void>;
};

/**
 * Builds the directory card. By default it asks the node at once; a screen
 * that should not reach for public node state while the wallet is locked
 * passes `{ autoLoad: false }` and calls `load()` itself.
 */
export function directoryBrowser(
  onPick: (entry: HandleEntry) => void,
  options: { autoLoad?: boolean } = {},
): DirectoryBrowser {
  const filter = el("input", {
    name: "handle-filter",
    placeholder: "@name or part of one",
    autocomplete: "off",
    spellcheck: "false",
    "aria-label": "Filter handles",
  });
  const count = el("p", { class: "feedback", "aria-live": "polite" }, "Reading the directory…");
  const list = el("ul", { class: "notes directory-list" });
  const refresh = el("button", { class: "button ghost", type: "button" }, "Refresh");

  let handles: HandleEntry[] = [];
  let loaded = false;
  let chosen = "";

  function paint(): void {
    list.replaceChildren();
    if (!loaded) return;
    if (handles.length === 0) {
      count.textContent = "No one has claimed a name on this node yet.";
      return;
    }
    const shown = filterHandles(handles, filter.value);
    if (shown.length === 0) {
      count.textContent = `No name matches "${filter.value.trim()}".`;
      return;
    }
    const query = filter.value.trim();
    count.textContent = query
      ? `${shown.length} of ${handles.length} names matching ${query}.`
      : `${shown.length} of ${handles.length} names on this node.`;
    for (const entry of shown) {
      const selected = entry.handle === chosen;
      const pick = el(
        "button",
        { class: "copy", type: "button", "aria-pressed": String(selected) },
        selected ? "selected" : "use",
      );
      pick.addEventListener("click", () => {
        chosen = entry.handle;
        onPick(entry);
        paint();
      });
      list.append(
        el(
          "li",
          { class: "note-row" },
          el(
            "span",
            { class: "grow" },
            el("strong", {}, `@${entry.handle}`),
            " ",
            el("code", {}, shortHex(entry.address.view_pk)),
          ),
          pick,
        ),
      );
    }
  }

  async function load(): Promise<void> {
    refresh.disabled = true;
    try {
      const state = await directory({ action: "status" });
      if (state.error) throw new Error(state.error);
      handles = state.handles;
      loaded = true;
      delete count.dataset.tone;
      paint();
    } catch (error) {
      loaded = false;
      list.replaceChildren();
      count.textContent = message(error);
      count.dataset.tone = "error";
    } finally {
      refresh.disabled = false;
    }
  }

  filter.addEventListener("input", paint);
  refresh.addEventListener("click", () => void load());
  if (options.autoLoad !== false) void load();

  return {
    element: el(
      "section",
      { class: "card form directory" },
      el("h2", {}, "People"),
      el(
        "p",
        { class: "card-note" },
        "Every @handle this node knows. Names are public; the key beside one is what you verify before paying it.",
      ),
      el("label", { class: "field" }, el("span", {}, "Filter"), filter),
      count,
      list,
      el("div", { class: "actions" }, refresh),
    ),
    load,
  };
}
