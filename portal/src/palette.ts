/**
 * The ⌘K palette: one input over the app's destinations and actions.
 *
 * It is a modal dialog with the same contract as the other overlays - focus
 * moves in on open, Tab stays inside, Escape closes and focus returns. The
 * caller owns the items and decides what a pick means.
 */

import { el } from "./ui.ts";

export type PaletteItem = {
  /** Stable id the caller acts on (a screen id, or an action's own name). */
  id: string;
  label: string;
  group: string;
  hint?: string;
};

export type Palette = {
  element: HTMLElement;
  open: () => void;
  close: () => void;
};

let count = 0;

export function mountPalette(
  items: PaletteItem[],
  onPick: (item: PaletteItem) => void,
): Palette {
  count += 1;
  const listId = `palette-list-${count}`;
  const input = el("input", {
    name: "palette",
    type: "text",
    placeholder: "Jump to a screen or run an action",
    autocomplete: "off",
    spellcheck: "false",
    role: "combobox",
    "aria-expanded": "true",
    "aria-controls": listId,
    "aria-autocomplete": "list",
    "aria-label": "Command palette",
  });
  const list = el("ul", { id: listId, class: "palette-list", role: "listbox" });
  const empty = el("p", { class: "palette-empty" }, "Nothing matches.");
  empty.hidden = true;

  const overlay = el(
    "div",
    { class: "palette", role: "dialog", "aria-modal": "true", "aria-label": "Command palette", hidden: "" },
    el("div", { class: "palette-panel" }, input, list, empty),
  );

  let matches: PaletteItem[] = items;
  let active = 0;
  let previous: Element | null = null;

  function render(): void {
    list.replaceChildren();
    empty.hidden = matches.length > 0;
    matches.forEach((item, index) => {
      const option = el(
        "li",
        {
          class: index === active ? "palette-item palette-item-active" : "palette-item",
          role: "option",
          "aria-selected": String(index === active),
          id: `${listId}-${index}`,
        },
        el("span", {}, item.label),
        el("span", { class: "palette-hint" }, item.hint ?? item.group),
      );
      option.addEventListener("pointerdown", (event) => {
        event.preventDefault();
        pick(item);
      });
      list.append(option);
    });
    input.setAttribute("aria-activedescendant", matches.length > 0 ? `${listId}-${active}` : "");
  }

  function filter(): void {
    const query = input.value.trim().toLowerCase();
    matches = query
      ? items.filter((item) =>
          `${item.label} ${item.group} ${item.hint ?? ""}`.toLowerCase().includes(query),
        )
      : items;
    active = 0;
    render();
  }

  function pick(item: PaletteItem): void {
    close();
    onPick(item);
  }

  function open(): void {
    previous = document.activeElement;
    overlay.hidden = false;
    input.value = "";
    matches = items;
    active = 0;
    render();
    input.focus();
  }

  function close(): void {
    if (overlay.hidden) return;
    overlay.hidden = true;
    if (previous instanceof HTMLElement) previous.focus();
  }

  input.addEventListener("input", filter);
  input.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      active = matches.length === 0 ? 0 : (active + 1) % matches.length;
      render();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      active = matches.length === 0 ? 0 : (active - 1 + matches.length) % matches.length;
      render();
    } else if (event.key === "Enter") {
      event.preventDefault();
      const item = matches[active];
      if (item) pick(item);
    } else if (event.key === "Escape") {
      event.preventDefault();
      close();
    } else if (event.key === "Tab") {
      event.preventDefault();
    }
  });
  overlay.addEventListener("pointerdown", (event) => {
    if (event.target === overlay) close();
  });

  return { element: overlay, open, close };
}
