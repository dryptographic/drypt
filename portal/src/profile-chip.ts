/**
 * The header's profile chip: which vault profile is live, and a popover to
 * switch or add one without diving into Settings.
 *
 * The shell is built before the vault gates, so nothing is read at mount:
 * the list is painted from custody every time the popover opens. A switch
 * reloads the page, because screens hold values read from the old profile.
 */

import {
  activeProfile,
  createProfile,
  custodyInstalled,
  profileNames,
  switchProfile,
} from "./custody";
import { el } from "./ui";

export function mountProfileChip(host: HTMLElement): () => void {
  const nameText = el("span", { "aria-live": "polite" }, "…");
  const chip = el(
    "span",
    { class: "chip idle profile-chip", "aria-label": "Active profile" },
    nameText,
  );
  const list = el("ul", { class: "notes profile-list" });
  const nameInput = el("input", {
    name: "profile",
    placeholder: "Treasury",
    autocomplete: "off",
    "aria-label": "New profile name",
  });
  const note = el("p", { class: "feedback", "aria-live": "polite" });
  const add = el("button", { class: "button ghost", type: "button" }, "Create profile");

  const panel = el(
    "div",
    { class: "node-panel profile-panel" },
    el("p", { class: "node-label" }, "Profiles"),
    list,
    el("div", { class: "form-row" }, el("label", { class: "field" }, nameInput)),
    el("div", { class: "actions" }, add),
    note,
  );

  const details = el("details", { class: "node-status profile-status" }, el("summary", {}, chip), panel);
  host.append(details);

  function paint(): void {
    note.textContent = "";
    if (!custodyInstalled()) {
      nameText.textContent = "locked";
      list.replaceChildren(
        el(
          "li",
          { class: "note-row" },
          el("span", { class: "grow" }, "Unlock the vault to switch profiles."),
        ),
      );
      add.disabled = true;
      return;
    }
    add.disabled = false;
    const active = activeProfile();
    if (nameText.textContent !== active) nameText.textContent = active;
    chip.className = "chip ok profile-chip";
    list.replaceChildren(
      ...profileNames().map((name) => {
        const isActive = name === active;
        const use = el(
          "button",
          { class: "copy", type: "button", "aria-label": `Switch to ${name}` },
          isActive ? "active" : "switch",
        );
        use.disabled = isActive;
        use.addEventListener("click", () => {
          if (switchProfile(name)) location.reload();
        });
        return el("li", { class: "note-row" }, el("span", { class: "grow" }, name), use);
      }),
    );
  }

  add.addEventListener("click", () => {
    if (!createProfile(nameInput.value)) {
      note.textContent = "A profile needs a unique name of 1 to 32 characters.";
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
    details.querySelector("summary")?.focus();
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
