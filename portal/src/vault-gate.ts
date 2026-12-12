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
  type CustodyCipher,
  type CustodyStorage,
} from "./custody.ts";
import {
  deleteSecret,
  isDesktop,
  vaultInit,
  vaultOpen,
  vaultSeal,
  vaultStatus,
  vaultUnlock,
} from "./desktop.ts";
import { dropletMark } from "./mark.ts";
import { el, message } from "./ui.ts";
import { loadVaultGlue } from "./wasm.ts";

/** OWASP's Argon2id baseline: 19 MiB, two passes, one lane. */
const KDF = { m: 19_456, t: 2, p: 1 } as const;

type Kdf = { salt: string; m: number; t: number; p: number };

type WebToken = { kdf: Kdf; nonce: string; sealed: string };

function storage(): CustodyStorage {
  return localStorage;
}

function randomHex(bytes: number): string {
  const buffer = new Uint8Array(bytes);
  crypto.getRandomValues(buffer);
  return Array.from(buffer, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function webToken(token: string): WebToken | null {
  try {
    const parsed: unknown = JSON.parse(token);
    if (typeof parsed !== "object" || parsed === null) return null;
    const value = parsed as Record<string, unknown>;
    const kdf = value.kdf as Record<string, unknown> | undefined;
    if (
      typeof value.nonce !== "string" ||
      typeof value.sealed !== "string" ||
      typeof kdf !== "object" ||
      kdf === null ||
      typeof kdf.salt !== "string" ||
      typeof kdf.m !== "number" ||
      typeof kdf.t !== "number" ||
      typeof kdf.p !== "number"
    ) {
      return null;
    }
    return {
      kdf: { salt: kdf.salt, m: kdf.m, t: kdf.t, p: kdf.p },
      nonce: value.nonce,
      sealed: value.sealed,
    };
  } catch {
    return null;
  }
}

function answer(raw: string): { value?: string; error?: string } {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return { error: "The vault bundle answered nothing." };
    const value = parsed as Record<string, unknown>;
    if (typeof value.error === "string") return { error: value.error };
    for (const field of ["key", "sealed", "opened"]) {
      if (typeof value[field] === "string") return { value: value[field] };
    }
    return { error: "The vault bundle answered in an unknown shape." };
  } catch {
    return { error: "The vault bundle answered malformed JSON." };
  }
}

async function deriveKey(passphrase: string, kdf: Kdf): Promise<string> {
  const glue = await loadVaultGlue();
  if (!glue) throw new Error("The in-page vault bundle is missing. Rebuild it with `pnpm wasm`.");
  const result = answer(glue.vault_key(passphrase, kdf.salt, kdf.m, kdf.t, kdf.p));
  if (result.value === undefined) throw new Error(result.error ?? "Key derivation failed.");
  return result.value;
}

async function webCipher(key: string, kdf: Kdf): Promise<CustodyCipher> {
  const glue = await loadVaultGlue();
  if (!glue) throw new Error("The in-page vault bundle is missing. Rebuild it with `pnpm wasm`.");
  return {
    async seal(plaintext) {
      const nonce = randomHex(12);
      const result = answer(glue.vault_seal(key, nonce, plaintext));
      if (result.value === undefined) throw new Error(result.error ?? "Sealing failed.");
      return JSON.stringify({ kdf, nonce, sealed: result.value });
    },
    async open(token) {
      const parsed = webToken(token);
      if (!parsed) return null;
      const result = answer(glue.vault_open(key, parsed.nonce, parsed.sealed));
      return result.value ?? null;
    },
  };
}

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
      name: "passphrase",
      type: "password",
      autocomplete: "current-password",
      placeholder: "vault passphrase",
      "aria-label": "Vault passphrase",
    });
    const confirm = el("input", {
      name: "confirm",
      type: "password",
      autocomplete: "new-password",
      placeholder: "confirm passphrase",
      "aria-label": "Confirm passphrase",
    });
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
          await deleteSecret("vault.master");
          location.reload();
        })();
      });
      panel.append(reset);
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
        const key = await deriveKey(passphrase.value, token.kdf);
        const cipher = await webCipher(key, token.kdf);
        const document = await openCustody(storage(), cipher);
        if (document === null) throw new Error("That passphrase does not open the vault.");
        installCustody(storage(), cipher, document);
        finish();
        return;
      }
      if (passphrase.value.length < 8) throw new Error("Use at least 8 characters.");
      if (passphrase.value !== confirm.value) throw new Error("The passphrases do not match.");
      const kdf: Kdf = { salt: randomHex(16), ...KDF };
      const key = await deriveKey(passphrase.value, kdf);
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

    async function prepare(): Promise<void> {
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
            "A master key is generated once and kept in your keychain - never in a settings file.";
          submit.textContent = "Create vault";
        }
        form.append(submit);
        return;
      }
      if (readVaultRecord(storage())) {
        lede.textContent =
          "Your passphrase decrypts this browser's notes and issuer keys. It never leaves the page.";
        passphrase.autocomplete = "current-password";
        form.append(passphrase, submit);
        passphrase.focus();
      } else {
        title.textContent = "Create your vault";
        lede.textContent =
          "Choose a passphrase: it encrypts your notes and issuer keys in this browser with Argon2id and ChaCha20-Poly1305.";
        submit.textContent = "Create vault";
        passphrase.autocomplete = "new-password";
        confirm.autocomplete = "new-password";
        form.append(passphrase, confirm, submit);
        passphrase.focus();
      }
    }

    void prepare().catch(fail);
  });
}
