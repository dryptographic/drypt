/**
 * The desktop window chrome.
 *
 * The shell runs borderless (`decorations: false`) so the window stays square;
 * these controls replace the native traffic lights. In a browser this module
 * does nothing. The commands live on the Rust side, so no Tauri JS package is
 * bundled into the portal.
 */

import { desktopInvoke } from "./desktop";

export function mountTitlebar(): void {
  const invoke = desktopInvoke();
  if (!invoke) return;

  document.body.classList.add("tauri");

  const control = (label: string, aria: string, action: () => void): HTMLButtonElement => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "window-button";
    button.textContent = label;
    button.setAttribute("aria-label", aria);
    button.addEventListener("click", action);
    return button;
  };

  const bar = document.createElement("div");
  bar.className = "titlebar";
  bar.setAttribute("data-tauri-drag-region", "");

  const title = document.createElement("span");
  title.className = "titlebar-title";
  title.setAttribute("data-tauri-drag-region", "");
  title.textContent = "drypt · desktop";

  const spacer = document.createElement("span");
  spacer.className = "grow";
  spacer.setAttribute("data-tauri-drag-region", "");

  const controls = document.createElement("div");
  controls.className = "window-controls";
  // No devtools button: the release shell does not compile devtools in. The
  // ⌘⌥I shortcut below stays for debug builds.
  controls.append(
    control("–", "Minimize", () => void invoke("window_minimize")),
    control("□", "Maximize or restore", () => void invoke("window_toggle_maximize")),
    control("×", "Close", () => void invoke("window_close")),
  );

  bar.append(title, spacer, controls);
  // Double-click is deliberately not handled here: Tauri's drag-region script
  // already toggles maximize on a double click (on macOS on mouseup, so a
  // moved cursor cancels it). A second handler toggled it straight back.
  document.body.prepend(bar);

  window.addEventListener("keydown", (event) => {
    if (event.metaKey && event.altKey && event.key.toLowerCase() === "i") {
      event.preventDefault();
      // Release shells do not compile devtools in; the command is then
      // unregistered and the shortcut is simply a no-op.
      void invoke("open_devtools").catch(() => {});
    }
  });
}
