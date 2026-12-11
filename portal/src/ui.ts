/** Minimal DOM helpers shared by the screens. */

type Child = Node | string;

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string> = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) {
    if (name === "class") node.className = value;
    else node.setAttribute(name, value);
  }
  node.append(...children);
  return node;
}

export function screenHead(eyebrow: string, title: string, lede: string): HTMLElement {
  return el(
    "header",
    { class: "head" },
    el("p", { class: "eyebrow" }, eyebrow),
    el("h1", {}, title),
    el("p", { class: "lede" }, lede),
  );
}

export function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function spinner(label: string): HTMLElement {
  return el(
    "div",
    { class: "loading", role: "status" },
    el("span", { class: "pulse", "aria-hidden": "true" }),
    label,
  );
}

export function problem(title: string, detail: string, retry?: () => void): HTMLElement {
  const box = el(
    "div",
    { class: "notice notice-error", role: "alert" },
    el("strong", {}, title),
    el("span", {}, detail),
  );
  if (retry) {
    const button = el("button", { class: "button ghost", type: "button" }, "Try again");
    button.addEventListener("click", retry);
    box.append(button);
  }
  return box;
}
