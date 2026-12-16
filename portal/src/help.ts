/**
 * The Help menu: replay the tour, or read the glossary.
 *
 * A `<details>` popover keeps keyboard behavior free; the glossary is a modal
 * dialog with Esc-to-close and a click-outside path.
 */

import { GLOSSARY } from "./glossary.ts";
import { el } from "./ui.ts";

export type HelpOptions = { onReplay: () => void };

export function mountHelp(host: HTMLElement, options: HelpOptions): void {
  const replay = el("button", { class: "help-entry", type: "button" }, "Replay the tour");
  const glossary = el("button", { class: "help-entry", type: "button" }, "Glossary");
  const learn = el("a", { class: "help-entry", href: "#/learn" }, "Learn drypt");
  const panel = el("div", { class: "help-panel" }, replay, glossary, learn);
  const details = el(
    "details",
    { class: "help-menu" },
    el("summary", { class: "help-summary", "aria-label": "Help" }, "?"),
    panel,
  );

  replay.addEventListener("click", () => {
    details.open = false;
    options.onReplay();
  });
  glossary.addEventListener("click", () => {
    details.open = false;
    openGlossary();
  });
  learn.addEventListener("click", () => {
    details.open = false;
  });

  host.append(details);
}

function openGlossary(): void {
  const close = el("button", { class: "button ghost", type: "button" }, "Close");
  const list = el("dl", { class: "glossary-list" });
  for (const entry of GLOSSARY) {
    list.append(el("dt", {}, entry.term), el("dd", {}, entry.definition));
  }
  const dialog = el(
    "div",
    {
      class: "glossary",
      role: "dialog",
      "aria-modal": "true",
      "aria-labelledby": "glossary-title",
      tabindex: "-1",
    },
    el(
      "div",
      { class: "glossary-panel" },
      el("header", { class: "glossary-head" }, el("h2", { id: "glossary-title" }, "Glossary"), close),
      list,
    ),
  );

  close.addEventListener("click", () => dialog.remove());
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      dialog.remove();
    } else if (event.key === "Tab") {
      // One focusable control: keep Tab on it instead of leaving the dialog.
      event.preventDefault();
      close.focus();
    }
  });
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.remove();
  });

  document.body.append(dialog);
  dialog.focus();
}
