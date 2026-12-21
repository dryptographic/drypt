/**
 * The gate in front of the shell: nothing renders until custody is unlocked.
 *
 * Desktop: the shell keeps the master key in the OS keychain and seals the
 * document, so the webview only ever holds ciphertext.
 * Web: a passphrase is stretched with Argon2id (wasm) into a key held in
 * memory for the session.
 */

import {
  emptyCustody,
  flushCustody,
  installCustody,
  openCustody,
	readVaultRecord,
	releaseCustody,
	VAULT_KEY,
	VAULT_SCHEMA,
	type CustodyCipher,
	type CustodyStorage,
	type VaultRecord,
} from "./custody.ts";
import {
  vaultForget,
  isDesktop,
  vaultInit,
  vaultOpen,
  vaultSeal,
  vaultStatus,
  vaultUnlock,
} from "./desktop.ts";
import { dropletMark } from "./mark.ts";
import { el, message } from "./ui.ts";
import {
  KDF,
  randomHex,
  readRecoveryKit,
  wasmPrimitives,
  webCipher,
  webToken,
} from "./vault-key.ts";

function storage(): CustodyStorage {
  return localStorage;
}

const primitives = wasmPrimitives();

const desktopCipher: CustodyCipher = {
  async seal(plaintext) {
    const sealed = await vaultSeal(plaintext);
    if (sealed === null) throw new Error("The shell could not seal the vault.");
    return sealed;
  },
  async open(token) {
    return vaultOpen(token);
  },
};

/**
 * Covers the app with the lock screen and resolves once custody is installed.
 * The overlay is removed on success; on failure it stays with the reason.
 */
export function mountVaultGate(): Promise<void> {
  return new Promise((resolve) => {
    const passphrase = el("input", {
      id: "gate-passphrase",
      name: "passphrase",
      type: "password",
      autocomplete: "current-password",
      placeholder: "vault passphrase",
      "aria-label": "Vault passphrase",
    });
    const confirm = el("input", {
      id: "gate-confirm",
      name: "confirm",
      type: "password",
      autocomplete: "new-password",
      placeholder: "confirm passphrase",
      "aria-label": "Confirm passphrase",
    });
    // A placeholder disappears once you type: the field keeps a visible name.
    const passphraseLabel = el("label", { class: "gate-label", for: "gate-passphrase" }, "Passphrase");
    const confirmLabel = el("label", { class: "gate-label", for: "gate-confirm" }, "Confirm passphrase");
    const submit = el("button", { class: "button", type: "submit" }, "Unlock");
    const form = el("form", { class: "gate-form" });
    // A hidden username lets password managers pair the passphrase with the
    // vault, and keeps Chrome's password-form heuristic quiet.
    form.append(
      el("input", {
        name: "username",
        type: "text",
        autocomplete: "username",
        value: "drypt vault",
        hidden: "true",
        "aria-hidden": "true",
        tabindex: "-1",
      }),
    );
    const feedback = el("p", { class: "feedback", "aria-live": "polite" });
    const title = el("h1", { id: "gate-title", tabindex: "-1" }, "Unlock your vault");
    // The copy swaps once the async vault probe answers; announce the swap.
    const lede = el("p", { class: "lede", "aria-live": "polite" });
    const panel = el(
      "div",
      { class: "gate-panel" },
      el("div", { class: "gate-art", "aria-hidden": "true" }, dropletMark(72)),
      title,
      lede,
      form,
      feedback,
    );
    const overlay = el(
      "div",
      { class: "gate", role: "dialog", "aria-modal": "true", "aria-labelledby": "gate-title" },
      panel,
    );
    // The gate is modal: the app behind it is inert until custody is installed,
    // so Tab and assistive tech cannot reach the shell underneath. The
    // attribute is restored to its prior state, never assumed absent.
    const host = document.querySelector<HTMLElement>("#app");
    const hostWasInert = host?.hasAttribute("inert") ?? false;
    host?.setAttribute("inert", "");
    document.body.append(overlay);
    title.focus();

    let busy = false;

    /**
     * The one dead end: a keychain key that no longer opens the stored vault.
     * Erasing is destructive, so it takes a second click.
     */
    function offerReset(): void {
      if (panel.querySelector(".gate-reset")) return;
      const reset = el(
        "button",
        { class: "onboarding-skip gate-reset", type: "button" },
        "Forget the stored vault and start over",
      );
      let armed = false;
      reset.addEventListener("click", () => {
        if (!armed) {
          armed = true;
          reset.textContent = "Click again to erase the stored vault";
          return;
        }
        void (async () => {
          localStorage.removeItem(VAULT_KEY);
          await vaultForget();
          location.reload();
        })();
      });
      panel.append(reset);
    }

    /** The web dead end: the passphrase is gone. Two clicks, then erase. */
    function offerWebReset(): void {
      if (panel.querySelector(".gate-reset")) return;
      const reset = el(
        "button",
        { class: "onboarding-skip gate-reset", type: "button" },
        "Forgot your passphrase? Erase this vault and start over",
      );
      let armed = false;
      reset.addEventListener("click", () => {
        if (!armed) {
          armed = true;
          reset.textContent = "Click again to erase it: its notes become unrecoverable";
          return;
        }
        localStorage.removeItem(VAULT_KEY);
        location.reload();
      });
      panel.append(reset);
    }

    /** Puts a recovery kit's vault record back, then reloads into unlock. */
    function offerRestore(): void {
      const input = el("input", {
        type: "file",
        accept: "application/json,.json",
        "aria-label": "Recovery kit file",
      });
      const note = el("p", { class: "feedback", "aria-live": "polite" });
      input.addEventListener("change", () => {
        void (async () => {
          const file = input.files?.[0];
          if (!file) return;
          try {
            const record = readRecoveryKit(await file.text());
            localStorage.setItem(VAULT_KEY, JSON.stringify(record));
            location.reload();
          } catch (error) {
            note.textContent = message(error);
            note.dataset.tone = "error";
          }
        })();
      });
      panel.append(
        el(
          "div",
          { class: "gate-restore" },
          el("p", { class: "lede" }, "Restoring a machine? Open the recovery kit you exported in Settings."),
          input,
          note,
        ),
      );
    }

    function fail(error: unknown): void {
      feedback.textContent = message(error);
      feedback.dataset.tone = "error";
    }

    function finish(): void {
      overlay.remove();
      if (host && !hostWasInert) host.removeAttribute("inert");
      resolve();
    }

    /** Keeps Tab inside the modal, the same contract as the onboarding tour. */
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

    async function unlockDesktop(): Promise<void> {
      const status = await vaultStatus();
      if (!status) throw new Error("The desktop bridge did not answer.");
      const unlocked = status.initialized ? await vaultUnlock() : await vaultInit();
      if (!unlocked?.unlocked) throw new Error("The shell did not unlock the vault.");
      const hadRecord = readVaultRecord(storage()) !== null;
      const document = await openCustody(storage(), desktopCipher);
      if (document === null && hadRecord) {
        offerReset();
        throw new Error("The key in your keychain does not open the stored vault.");
      }
      installCustody(storage(), desktopCipher, document ?? emptyCustody());
      await flushCustody();
      if (!hadRecord && readVaultRecord(storage()) === null) {
        releaseCustody();
        throw new Error("The vault could not be written to local storage.");
      }
      finish();
    }

    async function unlockWeb(): Promise<void> {
      const record = readVaultRecord(storage());
      if (record) {
        const token = webToken(record.token);
        if (!token) throw new Error("The stored vault is not readable by this version.");
        const key = await primitives.deriveKey(passphrase.value, token.kdf);
        const cipher = await webCipher(key, token.kdf);
        const document = await openCustody(storage(), cipher);
        if (document === null) throw new Error("That passphrase does not open the vault.");
        installCustody(storage(), cipher, document);
        finish();
        return;
      }
      if (passphrase.value.length < 12) throw new Error("Use at least 12 characters.");
      if (passphrase.value !== confirm.value) throw new Error("The passphrases do not match.");
      const kdf = { salt: randomHex(16), ...KDF };
      const key = await primitives.deriveKey(passphrase.value, kdf);
      const cipher = await webCipher(key, kdf);
      installCustody(storage(), cipher, emptyCustody());
      await flushCustody();
      if (readVaultRecord(storage()) === null) {
        releaseCustody();
        throw new Error("The vault could not be written to local storage.");
      }
      finish();
    }

    async function run(): Promise<void> {
      if (busy) return;
      busy = true;
      submit.disabled = true;
      feedback.textContent = "Working…";
      delete feedback.dataset.tone;
      try {
        if (isDesktop()) await unlockDesktop();
        else await unlockWeb();
      } catch (error) {
        fail(error);
      } finally {
        busy = false;
        submit.disabled = false;
      }
    }

    form.addEventListener("submit", (event) => {
      event.preventDefault();
      void run();
    });

	    /**
	     * The one-way door: a vault written before wallet identities existed.
	     * It cannot gain an @handle in place, so it is exported (web) and reset.
	     */
	    function showHardReset(record: VaultRecord): void {
	      title.textContent = "This vault predates wallet identities";
	      lede.textContent =
	        "drypt now starts every account with an @handle, and an older vault cannot be upgraded in place. Download its recovery kit first if you may need those notes later, then reset it.";
	      const confirmation = el("input", {
	        name: "reset",
	        placeholder: "type RESET",
	        autocomplete: "off",
	        spellcheck: "false",
	        "aria-label": "Type RESET to confirm the hard reset",
	      });
	      const reset = el("button", { class: "button danger", type: "button" }, "Reset this vault");
	      const note = el("p", { class: "feedback", "aria-live": "polite" });
	      reset.addEventListener("click", () => {
	        if (confirmation.value.trim() !== "RESET") {
	          note.textContent = "Type RESET to confirm.";
	          note.dataset.tone = "error";
	          return;
	        }
	        void (async () => {
	          localStorage.removeItem(VAULT_KEY);
	          if (isDesktop()) await vaultForget();
	          location.reload();
	        })();
	      });
	      form.append(
	        el(
	          "div",
	          { class: "form-row" },
	          el("label", { class: "field" }, el("span", {}, "Confirmation"), confirmation),
	        ),
	        reset,
	      );
	      panel.append(note);
	      if (!isDesktop()) {
	        const exportKit = el("button", { class: "button ghost", type: "button" }, "Download recovery kit");
	        exportKit.addEventListener("click", () => {
	          const kit = {
	            version: 1,
	            kind: "drypt-recovery",
	            exportedAt: new Date().toISOString(),
	            vault: record,
	          };
	          const blob = new Blob([JSON.stringify(kit, null, 2)], { type: "application/json" });
	          const url = URL.createObjectURL(blob);
	          const link = el("a", {
	            href: url,
	            download: `drypt-recovery-${new Date().toISOString().slice(0, 10)}.json`,
	          });
	          link.click();
	          URL.revokeObjectURL(url);
	          note.textContent = "Kit downloaded. Restoring it needs the same passphrase.";
	          note.dataset.tone = "ok";
	        });
	        panel.append(el("div", { class: "actions" }, exportKit));
	      }
	      confirmation.focus();
	    }

	    async function prepare(): Promise<void> {
	      const record = readVaultRecord(storage());
	      if (record && record.schema < VAULT_SCHEMA) {
	        showHardReset(record);
	        return;
	      }
	      if (isDesktop()) {
        const status = await vaultStatus();
        if (!status) throw new Error("The desktop bridge did not answer.");
        if (status.initialized) {
          lede.textContent =
            "The master key lives in your keychain. Unlock to open your notes and issuer keys.";
          submit.textContent = "Unlock";
        } else {
          title.textContent = "Create your vault";
          lede.textContent =
            "A master key is generated once and kept in your keychain; never in a settings file.";
          submit.textContent = "Create vault";
        }
        form.append(submit);
        return;
      }
      if (readVaultRecord(storage())) {
        lede.textContent =
          "Your passphrase decrypts this browser's notes and issuer keys. It never leaves the page.";
        passphrase.autocomplete = "current-password";
        form.append(passphraseLabel, passphrase, submit);
        offerWebReset();
        passphrase.focus();
      } else {
        title.textContent = "Create your vault";
        lede.textContent =
          "Choose a passphrase: it encrypts your notes and issuer keys in this browser with Argon2id and ChaCha20-Poly1305.";
        submit.textContent = "Create vault";
        passphrase.autocomplete = "new-password";
        confirm.autocomplete = "new-password";
        form.append(passphraseLabel, passphrase, confirmLabel, confirm, submit);
        offerRestore();
        passphrase.focus();
      }
    }

    void prepare().catch(fail);
  });
}
