/**
 * The header's account switcher: which account in this vault is live, with
 * its handle in view, and a popover to switch or open another without diving
 * into Settings.
 *
 * The shell is built before the vault gates, so nothing is read at mount: the
 * list is painted from custody every time the popover opens. A switch reloads
 * the page, because screens hold values read from the old account.
 */

import {
  activeProfile,
  createProfile,
  custodyInstalled,
  profileNames,
  switchProfile,
} from "./custody";
import { loadIdentity } from "./identity";
import { shortHex } from "./format";
import { el } from "./ui";

/** One letter: the avatar is a monogram of the account, not a face. */
function monogram(name: string): string {
  return [...name][0]?.toUpperCase() ?? "·";
}

function avatar(name: string): HTMLElement {
  return el("span", { class: "account-avatar", "aria-hidden": "true" }, monogram(name));
}

export function mountProfileChip(host: HTMLElement): () => void {
  const nameText = el("span", { class: "acct-name" }, "…");
  const handleText = el("span", { class: "account-handle" });
  const avatarSlot = el("span", { class: "account-avatar-slot" }, avatar("·"));
  const summary = el(
    "summary",
    { class: "account-pill", "aria-label": "Active account" },
    avatarSlot,
    el("span", { class: "account-meta" }, nameText, handleText),
    el("span", { class: "account-caret", "aria-hidden": "true" }),
  );

  const count = el("span", { class: "account-count" });
  const list = el("ul", { class: "account-list" });
  const nameInput = el("input", {
    name: "account",
    placeholder: "Treasury",
    autocomplete: "off",
    "aria-label": "New account name",
  });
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
    el(
      "div",
      { class: "account-create" },
      el("label", { class: "field" }, el("span", {}, "New account"), nameInput),
      add,
    ),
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
      nameText.textContent = "locked";
      handleText.textContent = "";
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
    const identity = loadIdentity();
    if (nameText.textContent !== active) nameText.textContent = active;
    handleText.textContent = identity ? `@${identity.handle}` : "no handle yet";
    avatarSlot.replaceChildren(avatar(active));

    const names = profileNames();
    count.textContent = names.length === 1 ? "1 account" : `${names.length} accounts`;
    list.replaceChildren(
      ...names.map((name) => {
        const isActive = name === active;
        const sub = isActive
          ? identity
            ? `@${identity.handle} · ${shortHex(identity.address.view_pk, 6, 4)}`
            : "the live account"
          : "another account in this vault";
        const use = el(
          "button",
          { class: "account-switch", type: "button", "aria-label": `Switch to ${name}` },
          isActive ? "active" : "switch",
        );
        use.disabled = isActive;
        use.addEventListener("click", () => {
          if (switchProfile(name)) location.reload();
        });
        return el(
          "li",
          { class: `account-row${isActive ? " is-active" : ""}` },
          avatar(name),
          el(
            "span",
            { class: "account-row-copy" },
            el("span", { class: "account-row-name" }, name),
            el("span", { class: "account-row-sub" }, sub),
          ),
          use,
        );
      }),
    );
  }

  add.addEventListener("click", () => {
    if (!createProfile(nameInput.value)) {
      note.textContent = "An account needs a unique name of 1 to 32 characters.";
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
