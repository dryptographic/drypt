/**
 * The gate after the vault: every account is a wallet with an @handle.
 *
 * A fresh vault gets a 24-word phrase (shown once), a wallet, and a handle.
 * A vault that already holds an identity unlocks with its phrase and keeps
 * its name. Either way nothing renders until the identity is stored, and the
 * overlay is modal with the vault gate's contract: the shell stays inert and
 * Tab is trapped inside the panel.
 */

import { activeProfile, profileNames, switchProfile } from "./custody.ts";
import { shortHex } from "./format.ts";
import {
  loadIdentity,
  normalizeHandle,
  profileLabel,
  sameAddress,
  saveIdentity,
  type Identity,
  type WalletAddress,
} from "./identity.ts";
import { object, exact, text } from "./json.ts";
import { dropletMark } from "./mark.ts";
import { directory } from "./rpc.ts";
import { unlockSession, type WalletSession } from "./session.ts";
import { el, message } from "./ui.ts";
import { checkPhrase, newPhrase } from "./wasm.ts";

/** A claim signed by the unlocked wallet, before it reaches the node. */
type Claim = {
  handle: string;
  address: WalletAddress;
  verifying_key: string;
  signature: string;
};

function randomHex(bytes: number): string {
  const buffer = new Uint8Array(bytes);
  crypto.getRandomValues(buffer);
  return Array.from(buffer, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** The wallet's signed claim, decoded strictly. */
function decodeClaim(raw: string): Claim {
  const answer = object(JSON.parse(raw), "handle claim");
  if ("error" in answer) {
    exact(answer, "handle claim", ["error"]);
    throw new Error(text(answer.error, "handle claim error"));
  }
  exact(answer, "handle claim", ["address", "handle", "signature", "verifying_key"]);
  const address = object(answer.address, "handle claim.address");
  exact(address, "handle claim.address", ["spend_pk", "view_pk"]);
  return {
    handle: text(answer.handle, "handle claim.handle"),
    address: {
      view_pk: text(address.view_pk, "handle claim.address.view_pk"),
      spend_pk: text(address.spend_pk, "handle claim.address.spend_pk"),
    },
    verifying_key: text(answer.verifying_key, "handle claim.verifying_key"),
    signature: text(answer.signature, "handle claim.signature"),
  };
}

/**
 * Covers the app until a wallet identity exists and resolves, then resolves.
 * The overlay is removed on success; on failure it stays with the reason.
 */
export function mountIdentityGate(): Promise<void> {
  return new Promise((resolve) => {
    const stored = loadIdentity();

    const title = el("h1", { id: "identity-title", tabindex: "-1" });
    const lede = el("p", { class: "lede" });
    const body = el("div", { class: "identity-body" });
    const feedback = el("p", { class: "feedback", "aria-live": "polite" });
    const panel = el(
      "div",
      { class: "gate-panel identity-panel" },
      el("div", { class: "gate-art", "aria-hidden": "true" }, dropletMark(72)),
      title,
      lede,
      body,
      feedback,
    );
    const overlay = el(
      "div",
      { class: "gate", role: "dialog", "aria-modal": "true", "aria-labelledby": "identity-title" },
      panel,
    );

    const host = document.querySelector<HTMLElement>("#app");
    const hostWasInert = host?.hasAttribute("inert") ?? false;
    host?.setAttribute("inert", "");
    document.body.append(overlay);
    title.focus();

    let busy = false;
    /** The phrase this session claimed with, kept only for a conflict retry. */
    let sessionPhrase = "";

    function say(message: string, tone: "error" | "ok" | null = null): void {
      feedback.textContent = message;
      if (tone) feedback.dataset.tone = tone;
      else delete feedback.dataset.tone;
    }

    function finish(): void {
      overlay.remove();
      if (host && !hostWasInert) host.removeAttribute("inert");
      resolve();
    }

    /** Keeps Tab inside the modal, the same contract as the vault gate. */
    function trap(event: KeyboardEvent): void {
      const focusable = [
        ...overlay.querySelectorAll<HTMLElement>(
          "button, [href], input, select, textarea, [tabindex]:not([tabindex='-1'])",
        ),
      ].filter((node) => !node.hasAttribute("disabled") && !node.hidden);
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      const current = document.activeElement;
      if (!overlay.contains(current)) {
        event.preventDefault();
        first.focus();
      } else if (event.shiftKey && (current === first || current === overlay || current === title)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && current === last) {
        event.preventDefault();
        first.focus();
      }
    }

    overlay.addEventListener("keydown", (event) => {
      if (event.key === "Tab") trap(event);
    });

    /**
     * Registers the signed claim and refuses to trust the node's answer
     * blindly: the recorded address must be the one the wallet signed for.
     */
    async function register(claim: Claim): Promise<void> {
      const state = await directory({
        action: "register",
        handle: claim.handle,
        address: claim.address,
        verifying_key: claim.verifying_key,
        signature: claim.signature,
      });
      if (state.error) throw new Error(state.error);
      if (!state.entry || state.entry.handle !== claim.handle) {
        throw new Error(`The node did not record @${claim.handle}.`);
      }
      if (!sameAddress(state.entry.address, claim.address)) {
        throw new Error(`The node recorded a different address for @${claim.handle}.`);
      }
    }

    /**
     * A stored identity must still resolve to this wallet. A node that lost
     * the directory gets the signed claim again; a name taken by someone else
     * is a conflict the user resolves by choosing another handle.
     */
    async function ensureResolves(identity: Identity): Promise<void> {
      const state = await directory({ action: "lookup", handle: identity.handle });
      if (state.error) throw new Error(state.error);
      if (state.entry) {
        if (
          !sameAddress(state.entry.address, identity.address) ||
          state.entry.verifying_key !== identity.verifying_key
        ) {
          throw new ConflictError(identity.handle);
        }
        return;
      }
      await register({ ...identity });
    }

    class ConflictError extends Error {
      constructor(handle: string) {
        super(`@${handle} is now claimed by another wallet on this node.`);
        this.name = "ConflictError";
      }
    }

    /** Unlocks the wallet and verifies it is the one the identity names. */
    async function unlock(phrase: string): Promise<WalletSession & { mode: "full" }> {
      const session = await unlockSession(phrase);
      if (!session || session.mode !== "full") {
        throw new Error("The wallet bundle is missing. Rebuild it with `pnpm wasm`.");
      }
      if (stored && !sameAddress(session.address, stored.address)) {
        throw new Error(
          `That phrase is a different wallet. @${stored.handle} belongs to ${shortHex(stored.address.spend_pk)}.`,
        );
      }
      return session;
    }

    /** Signs a claim for `rawHandle` with the unlocked wallet. */
    async function claim(rawHandle: string): Promise<void> {
      const handle = normalizeHandle(rawHandle);
      if (!handle) {
        throw new Error("A handle is 3-20 characters: a letter first, then letters, digits or _.");
      }
      const session = await unlock(sessionPhrase);
      if (!session.wallet.handle_claim) {
        throw new Error("This wallet bundle is older than handles. Rebuild it with `pnpm wasm`.");
      }
      const signed = decodeClaim(session.wallet.handle_claim(JSON.stringify({ handle })));
      if (!sameAddress(signed.address, session.address)) {
        throw new Error("The claim does not name this wallet's address.");
      }
      await register(signed);
      saveIdentity({
        handle: signed.handle,
        address: signed.address,
        verifying_key: signed.verifying_key,
        signature: signed.signature,
        claimed_at: new Date().toISOString(),
      });
      finish();
    }

    /** Runs one action with the busy flag, reporting failures in place. */
    function run(action: () => Promise<void>): void {
      if (busy) return;
      busy = true;
      say("Working…");
      action()
        .catch((error: unknown) => {
          say(message(error), "error");
          if (error instanceof ConflictError) showConflict(error);
        })
        .finally(() => {
          busy = false;
        });
    }

    // ---- named wallet: unlock and verify -----------------------------------

    function showNamed(identity: Identity): void {
      title.textContent = `@${identity.handle}`;
      lede.textContent = `Unlock @${identity.handle} to continue. The name is bound to ${shortHex(identity.address.spend_pk)}.`;
      const phrase = el("input", {
        name: "phrase",
        type: "password",
        autocomplete: "current-password",
        placeholder: "recovery phrase",
        "aria-label": "Recovery phrase",
      });
      const submit = el("button", { class: "button", type: "submit" }, "Unlock");
      const form = el("form", { class: "gate-form" }, phrase, submit);
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        sessionPhrase = phrase.value;
        run(async () => {
          await unlock(sessionPhrase);
          await ensureResolves(identity);
          finish();
        });
      });
      body.replaceChildren(form);
      phrase.focus();
    }

    /** The name was taken elsewhere: offer another one, never rebind. */
    function showConflict(conflict: ConflictError): void {
      const handle = el("input", {
        name: "handle",
        placeholder: "@newname",
        autocomplete: "off",
        spellcheck: "false",
        "aria-label": "Another handle",
      });
      const submit = el("button", { class: "button", type: "submit" }, "Claim another handle");
      const form = el("form", { class: "gate-form" }, handle, submit);
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        run(() => claim(handle.value));
      });
      body.replaceChildren(
        el("p", { class: "card-note" }, conflict.message, " The old name is not yours any more; choose a new one."),
        form,
      );
      handle.focus();
    }

    // ---- unnamed wallet: create or restore --------------------------------

    function showUnnamed(): void {
      title.textContent = "Name your wallet";
      lede.textContent =
        "Your @handle is how people find you. It is signed by your wallet and attached to its address, not stored on any server that could take it away.";

      const choice = el("div", { class: "gate-choice", role: "tablist", "aria-label": "Wallet source" });
      const createTab = el("button", { class: "tab", type: "button", role: "tab" }, "Create a wallet");
      const restoreTab = el("button", { class: "tab", type: "button", role: "tab" }, "Use an existing phrase");
      choice.append(createTab, restoreTab);

      const slot = el("div", { class: "identity-slot" });
      // A fresh account is empty, and this gate covers the shell that holds
      // the switcher: without this row, opening an account by mistake would
      // strand the vault's other accounts behind it.
      const back = accountRow();
      body.replaceChildren(...(back ? [back] : []), choice, slot);

      function select(mode: "create" | "restore"): void {
        createTab.setAttribute("aria-selected", String(mode === "create"));
        restoreTab.setAttribute("aria-selected", String(mode === "restore"));
        if (mode === "create") showCreate(slot);
        else showRestore(slot);
      }
      createTab.addEventListener("click", () => select("create"));
      restoreTab.addEventListener("click", () => select("restore"));
      select("create");
    }

    /** The other accounts in this vault, so an empty one is never a dead end. */
    function accountRow(): HTMLElement | null {
      const others = profileNames().filter((name) => name !== activeProfile());
      if (others.length === 0) return null;
      const row = el(
        "div",
        { class: "gate-accounts" },
        el("span", { class: "gate-accounts-label" }, others.length === 1 ? "Another account:" : "Other accounts:"),
      );
      for (const name of others) {
        const button = el("button", { class: "gate-account", type: "button" }, profileLabel(name));
        button.addEventListener("click", () => {
          if (switchProfile(name)) location.reload();
        });
        row.append(button);
      }
      return row;
    }

    function handleField(): HTMLInputElement {
      return el("input", {
        name: "handle",
        placeholder: "@yourname",
        autocomplete: "off",
        spellcheck: "false",
        "aria-label": "Your handle",
      });
    }

    function showCreate(slot: HTMLElement): void {
      const words = el("ol", { class: "phrase-words", "aria-label": "Your recovery phrase" });
      let phrase = "";

      async function generate(): Promise<void> {
        const generated = await newPhrase(randomHex(32));
        if (!generated) {
          say("The wallet bundle is missing. Rebuild it with `pnpm wasm`.", "error");
          return;
        }
        phrase = generated;
        words.replaceChildren(
          ...generated.split(" ").map((word, index) =>
            el(
              "li",
              {},
              el("span", { class: "phrase-index", "aria-hidden": "true" }, String(index + 1).padStart(2, "0")),
              el("span", {}, word),
            ),
          ),
        );
      }

      const wrote = el("input", { type: "checkbox", name: "wrote" });
      const handle = handleField();
      const submit = el("button", { class: "button", type: "submit" }, "Claim my handle");
      const regenerate = el("button", { class: "button ghost", type: "button" }, "Generate another");
      regenerate.addEventListener("click", () => {
        void generate();
      });
      const form = el("form", { class: "gate-form" });
      form.append(
        el("p", { class: "card-note" }, "These 24 words are your wallet. Anyone who reads them can spend what it holds, and no one, not this app, not the node, can restore them for you."),
        words,
        el("label", { class: "check" }, wrote, el("span", {}, "I wrote the 24 words down")),
        el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Handle"), handle)),
        el("div", { class: "actions" }, submit, regenerate),
      );
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        if (phrase === "") {
          say("The phrase is not ready yet. Generate one first.", "error");
          return;
        }
        if (!wrote.checked) {
          say("Write the 24 words down first: they are the only copy.", "error");
          return;
        }
        sessionPhrase = phrase;
        run(() => claim(handle.value));
      });
      slot.replaceChildren(form);
      void generate();
    }

    function showRestore(slot: HTMLElement): void {
      const phrase = el("textarea", {
        name: "phrase",
        rows: "3",
        autocomplete: "off",
        spellcheck: "false",
        placeholder: "your 24 words, in order",
        "aria-label": "Recovery phrase",
      });
      const hint = el("p", { class: "card-note" });
      phrase.addEventListener("blur", () => {
        void (async () => {
          const verdict = await checkPhrase(phrase.value);
          if (!verdict || verdict.ok || !phrase.value.trim()) {
            hint.textContent = "";
            return;
          }
          hint.textContent = `This does not look like a drypt phrase: ${verdict.reason}. It still works, but check for typos.`;
        })();
      });
      const handle = handleField();
      const submit = el("button", { class: "button", type: "submit" }, "Claim my handle");
      const form = el("form", { class: "gate-form" });
      form.append(
        el("p", { class: "card-note" }, "Your phrase derives your keys in this page. It is never sent anywhere."),
        el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Recovery phrase"), phrase)),
        hint,
        el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Handle"), handle)),
        el("div", { class: "actions" }, submit),
      );
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        if (!phrase.value.trim()) {
          say("Enter your recovery phrase.", "error");
          return;
        }
        sessionPhrase = phrase.value;
        run(() => claim(handle.value));
      });
      slot.replaceChildren(form);
      phrase.focus();
    }

    if (stored) showNamed(stored);
    else showUnnamed();
  });
}
