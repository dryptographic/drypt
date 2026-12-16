/**
 * The header's account switcher: which account in this vault is live, with
 * its @handle in view, and a popover to switch or open another without diving
 * into Settings.
 *
 * An account is labelled by its @handle alone. The local name that keys it in
 * the vault document is generated, never shown: identity is the handle the
 * wallet signed for.
 *
 * The shell is built before the vault gates, so nothing is read at mount: the
 * list is painted from custody every time the popover opens. A switch reloads
 * the page, because screens hold values read from the old account.
 */

import {
  activeProfile,
  createAccount,
  custodyInstalled,
  profileNames,
  switchProfile,
} from "./custody";
import { profileLabel } from "./identity";
import { el } from "./ui";

export function mountProfileChip(host: HTMLElement): () => void {
  const handleText = el("span", { class: "account-handle" }, "…");
  const summary = el(
    "summary",
    { class: "account-pill", "aria-label": "Active account" },
    handleText,
    el("span", { class: "account-caret", "aria-hidden": "true" }),
  );

  const count = el("span", { class: "account-count" });
  const list = el("ul", { class: "account-list" });
  const note = el("p", { class: "feedback", "aria-live": "polite" });
  const add = el("button", { class: "button ghost", type: "button" }, "Open another account");

  const panel = el(
    "div",
    { class: "node-panel account-panel" },
    el(
      "div",
      { class: "account-panel-head" },
      el("p", { class: "node-label" }, "Accounts"),
      count,
    ),
    list,
    el("div", { class: "account-create" }, add),
    note,
    el(
      "p",
      { class: "card-note" },
      "Switching reloads the portal: every screen re-reads this account's custody.",
    ),
  );

  const details = el("details", { class: "node-status account-status" }, summary, panel);
  host.append(details);

  function paint(): void {
    note.textContent = "";
    delete note.dataset.tone;
    if (!custodyInstalled()) {
      handleText.textContent = "locked";
      count.textContent = "";
      add.disabled = true;
      list.replaceChildren(
        el(
          "li",
          { class: "account-row" },
          el("span", { class: "grow" }, "Unlock the vault to switch accounts."),
        ),
      );
      return;
    }
    add.disabled = false;
    const active = activeProfile();
    handleText.textContent = profileLabel(active);

    const names = profileNames();
    count.textContent = names.length === 1 ? "1 account" : `${names.length} accounts`;
    list.replaceChildren(
      ...names.map((name) => {
        const isActive = name === active;
        const label = profileLabel(name);
        const use = el(
          "button",
          { class: "account-switch", type: "button", "aria-label": `Switch to ${label}` },
          isActive ? "active" : "switch",
        );
        use.disabled = isActive;
        use.addEventListener("click", () => {
          if (switchProfile(name)) location.reload();
        });
        return el(
          "li",
          { class: `account-row${isActive ? " is-active" : ""}` },
          el("span", { class: "account-row-name" }, label),
          use,
        );
      }),
    );
  }

  add.addEventListener("click", () => {
    if (createAccount() === null) {
      note.textContent = "Open another account from an unlocked vault.";
      note.dataset.tone = "error";
      return;
    }
    location.reload();
  });

  details.addEventListener("toggle", () => {
    if (details.open) paint();
  });

  // Same popover contract as the node chip: Escape and an outside click close.
  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !details.open) return;
    details.open = false;
    summary.focus();
  }
  function onPointerDown(event: PointerEvent): void {
    if (!details.open) return;
    if (event.target instanceof Node && details.contains(event.target)) return;
    details.open = false;
  }
  document.addEventListener("keydown", onKeydown);
  document.addEventListener("pointerdown", onPointerDown);

  paint();
  return () => {
    document.removeEventListener("keydown", onKeydown);
    document.removeEventListener("pointerdown", onPointerDown);
  };
}
