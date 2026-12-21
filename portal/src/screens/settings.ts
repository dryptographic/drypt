import {
  activeProfile,
  createAccount,
  custodyInstalled,
  deleteProfile,
  flushCustody,
  profileNames,
  readVaultRecord,
  releaseCustody,
  switchProfile,
  VAULT_KEY,
} from "../custody.ts";
import { profileLabel } from "../identity.ts";
import {
  deleteSecret,
  isDesktop,
  nodeStart,
  nodeStatus,
  nodeStop,
  nodeToken,
  setNodeEndpoint,
  setSecret,
} from "../desktop.ts";
import { shortHex } from "../format.ts";
import { loadWatchAccount } from "../watch.ts";
import {
  currentAuthToken,
  fetchStatus,
  nodeEndpoint,
  setAuthToken,
  setEndpoint,
  setTransport,
} from "../rpc.ts";
import { IDLE_CHOICES, loadSettings, saveSettings } from "../settings.ts";
import { arm, el, message, nodeProblem, problem, screenHead } from "../ui.ts";
import { changePassphrase, recoveryKit, restoreRecoveryKit } from "../vault-key.ts";
import { loadWasmNode } from "../wasm.ts";

/**
 * Settings: the vault's lock behavior, what the app shows, where it dials,
 * a recovery kit, and the one irreversible action.
 *
 * Every change is explicit, nothing applies until Save, and the node
 * section reports whether the saved configuration actually answers.
 */
export function mountSettings(root: HTMLElement): () => void {
  const current = loadSettings();
  const feedback = el("p", { class: "feedback", "aria-live": "polite" });

  const idle = el("select", { name: "idle" });
  for (const minutes of IDLE_CHOICES) {
    idle.append(
      el("option", { value: String(minutes) }, minutes === 0 ? "Never (lock manually)" : `${minutes} minute${minutes === 1 ? "" : "s"}`),
    );
  }
  idle.value = String(current.idleMinutes);

  const lockOnHide = el("input", { type: "checkbox", name: "lock-on-hide" });
  lockOnHide.checked = current.lockOnHide;
  const hideBalances = el("input", { type: "checkbox", name: "hide-balances" });
  hideBalances.checked = current.hideBalances;

  const endpoint = el("input", {
    name: "endpoint",
    placeholder: nodeEndpoint() || "the node this build talks to",
    value: current.nodeEndpoint,
    spellcheck: "false",
    autocomplete: "off",
  });
  const transport = el("select", { name: "transport" });
  transport.append(
    el("option", { value: "http" }, "HTTP to a node"),
    el("option", { value: "wasm" }, "In-page node (wasm)"),
  );
  transport.value = current.transport;
  const token = el("input", {
    name: "token",
    type: "password",
    autocomplete: "off",
    placeholder: "bearer token, if the node requires one",
    value: currentAuthToken(),
  });

  // Each section saves only what it shows: a toggle changed above must not be
  // carried along by a node Save, and the reverse.
  const privacySave = el("button", { class: "button", type: "button" }, "Save preferences");
  const privacyFeedback = el("p", { class: "feedback", "aria-live": "polite" });
  privacySave.addEventListener("click", () => {
    saveSettings({
      idleMinutes: Number(idle.value),
      lockOnHide: lockOnHide.checked,
      hideBalances: hideBalances.checked,
    });
    privacyFeedback.textContent = "Saved. Lock behavior and display apply immediately.";
    privacyFeedback.dataset.tone = "ok";
  });

  const save = el("button", { class: "button", type: "button" }, "Save node");
  save.addEventListener("click", () => {
    void (async () => {
      save.disabled = true;
      try {
        const wanted = transport.value === "wasm" ? "wasm" : "http";
        // The in-page node is loaded lazily: asking for it without the bundle
        // would silently keep HTTP while Settings claimed wasm. Load it first
        // and keep the old choice when it is missing.
        if (wanted === "wasm" && !(await loadWasmNode())) {
          transport.value = current.transport === "wasm" ? "http" : current.transport;
          throw new Error(
            "The in-page node bundle is not available. Rebuild it with `pnpm wasm`; the transport stays on HTTP.",
          );
        }
        const next = saveSettings({
          nodeEndpoint: endpoint.value.trim().replace(/\/+$/, ""),
          transport: wanted,
        });
        setEndpoint(next.nodeEndpoint);
        setTransport(next.transport);
        const presented = token.value.trim();
        setAuthToken(presented);
        if (isDesktop()) {
          const stored = await setNodeEndpoint(next.nodeEndpoint);
          if (stored === null && next.nodeEndpoint) {
            throw new Error("The shell did not accept the node endpoint.");
          }
          // The keychain is the only durable home for a bearer token; the
          // preferences never hold it.
          const kept = presented
            ? await setSecret("node.token", presented)
            : await deleteSecret("node.token");
          if (!kept) throw new Error("The shell did not accept the node token.");
        }
        feedback.textContent = isDesktop()
          ? "Saved. The token is in your keychain."
          : "Saved. The token is kept for this session only.";
        feedback.dataset.tone = "ok";
      } catch (error) {
        feedback.textContent = message(error);
        feedback.dataset.tone = "error";
      } finally {
        save.disabled = false;
      }
    })();
  });

  const test = el("button", { class: "button ghost", type: "button" }, "Test the saved node");
  const testSlot = el("div", { class: "slot", "aria-live": "polite" });
  test.addEventListener("click", () => {
    void (async () => {
      test.disabled = true;
      testSlot.replaceChildren(el("p", { class: "feedback" }, "Asking the saved node…"));
      try {
        // /health can answer while every real call fails (a stale token, a
        // half-started node), so the probe is the contract itself.
        const status = await fetchStatus();
        testSlot.replaceChildren(
          el("p", { class: "feedback" }, `Contract answered · height ${status.height}`),
        );
      } catch (error) {
        testSlot.replaceChildren(problem("Node unreachable", nodeProblem(error)));
      } finally {
        test.disabled = false;
      }
    })();
  });

  // The node process this app owns: start, stop, and the way out of the
  // window for anyone who wants the node without the webview's memory.
  const processSlot = el("div", { class: "slot" });
  if (isDesktop()) {
    const line = el("p", { class: "card-note", "aria-live": "polite" }, "Checking the node process\u2026");
    const start = el("button", { class: "button ghost", type: "button" }, "Start node");
    const stop = el("button", { class: "button ghost", type: "button" }, "Stop node");
    const paint = async (): Promise<void> => {
      const status = await nodeStatus();
      if (!status) {
        line.textContent = "The node process runs outside this app.";
        start.disabled = true;
        stop.disabled = true;
        return;
      }
      const phase = status.starting ? "starting" : status.running ? "running" : "stopped";
      line.textContent = status.error
        ? `Node process: ${phase} \u00b7 ${status.error}`
        : `Node process: ${phase} \u00b7 ${status.endpoint}`;
      start.disabled = status.starting;
      stop.disabled = !status.running;
    };
    start.addEventListener("click", () => {
      start.disabled = true;
      void (async () => {
        await nodeStart();
        // A respawned node gets a fresh per-launch token.
        const token = await nodeToken();
        if (token !== null) setAuthToken(token);
        await paint();
      })();
    });
    stop.addEventListener("click", () => {
      stop.disabled = true;
      void (async () => {
        if (await nodeStop()) setAuthToken("");
        await paint();
      })();
    });
    void paint();
    processSlot.append(
      line,
      el("div", { class: "actions" }, start, stop),
      el(
        "p",
        { class: "card-note" },
        "Closing the app stops this node. To keep one running with no window open, run ",
        el("code", {}, "drypt node start"),
        " in a terminal; the app connects to it like any other node (docs/run-a-node.md).",
      ),
    );
  }

  const exportSlot = el("div", { class: "slot" });
  if (isDesktop()) {
    exportSlot.append(
      el(
        "p",
        { class: "card-note" },
        "This vault is sealed with the master key in your keychain, and that key is the recovery root. A recovery kit cannot open it on another machine: keep the keychain (and its login) backed up instead.",
      ),
    );
  } else {
    const exportButton = el("button", { class: "button ghost", type: "button" }, "Download recovery kit");
    exportButton.addEventListener("click", () => {
      const record = readVaultRecord();
      if (!record) {
        exportSlot.replaceChildren(problem("Nothing to export", "No vault is stored in this browser."));
        return;
      }
      const kit = recoveryKit(record);
      const blob = new Blob([JSON.stringify(kit, null, 2)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const link = el("a", { href: url, download: `drypt-recovery-${new Date().toISOString().slice(0, 10)}.json` });
      link.click();
      URL.revokeObjectURL(url);
      exportSlot.replaceChildren(
        el("p", { class: "feedback" }, "Kit downloaded. It is only as safe, and as useful, as your passphrase."),
      );
    });
    // Restores a kit over this browser's vault: the kit is the encrypted
    // vault itself, written in place of the current record.
    const kitInput = el("input", {
      type: "file",
      accept: "application/json,.json",
      "aria-label": "Recovery kit file",
    });
    const restoreButton = el("button", { class: "button ghost", type: "button" }, "Restore a recovery kit");
    const restoreFeedback = el("p", { class: "feedback", "aria-live": "polite" });
    arm(
      restoreButton,
      () => {
        const file = kitInput.files?.[0];
        if (!file) return;
        void (async () => {
          try {
            // Let any queued save finish, then drop the live custody: a write
            // landing after the restore would seal the old vault over the kit.
            await flushCustody();
            releaseCustody();
            restoreRecoveryKit(localStorage, await file.text());
            restoreFeedback.textContent = "Kit restored. Reloading into unlock\u2026";
            restoreFeedback.dataset.tone = "ok";
            location.reload();
          } catch (error) {
            restoreFeedback.textContent = message(error);
            restoreFeedback.dataset.tone = "error";
          }
        })();
      },
      "replace this vault",
      () => {
        if (kitInput.files?.[0]) return true;
        restoreFeedback.textContent = "Choose a recovery kit file first.";
        restoreFeedback.dataset.tone = "error";
        return false;
      },
    );
    exportSlot.append(
      el(
        "p",
        { class: "card-note" },
        "The kit is the encrypted vault itself: keep it somewhere durable. Restoring it needs the same passphrase, and the passphrase alone is not enough without it.",
      ),
      el("div", { class: "actions" }, exportButton),
      el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Recovery kit file"), kitInput)),
      el("div", { class: "actions" }, restoreButton),
      restoreFeedback,
    );
  }

  // Changing the passphrase re-seals the same vault under a fresh salt.
  // Desktop vaults are sealed by the keychain master key, not a passphrase.
  const passphraseSlot = el("div", { class: "slot" });
  if (!isDesktop()) {
    const currentPass = el("input", {
      name: "current-passphrase",
      type: "password",
      autocomplete: "current-password",
      "aria-label": "Current passphrase",
    });
    const nextPass = el("input", {
      name: "new-passphrase",
      type: "password",
      autocomplete: "new-password",
      "aria-label": "New passphrase",
    });
    const confirmPass = el("input", {
      name: "confirm-passphrase",
      type: "password",
      autocomplete: "new-password",
      "aria-label": "Confirm new passphrase",
    });
    const changeButton = el("button", { class: "button", type: "button" }, "Change passphrase");
    const changeFeedback = el("p", { class: "feedback", "aria-live": "polite" });
    changeButton.addEventListener("click", () => {
      void (async () => {
        if (nextPass.value !== confirmPass.value) {
          changeFeedback.textContent = "The new passphrases do not match.";
          changeFeedback.dataset.tone = "error";
          return;
        }
        changeButton.disabled = true;
        changeFeedback.textContent = "Re-sealing the vault\u2026";
        delete changeFeedback.dataset.tone;
        try {
          await changePassphrase(localStorage, currentPass.value, nextPass.value);
          currentPass.value = "";
          nextPass.value = "";
          confirmPass.value = "";
          changeFeedback.textContent = "Passphrase changed. Your next unlock uses the new one.";
          changeFeedback.dataset.tone = "ok";
        } catch (error) {
          changeFeedback.textContent = message(error);
          changeFeedback.dataset.tone = "error";
        } finally {
          changeButton.disabled = false;
        }
      })();
    });
    passphraseSlot.append(
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Current passphrase"), currentPass),
        el("label", { class: "field" }, el("span", {}, "New passphrase"), nextPass),
        el("label", { class: "field" }, el("span", {}, "Confirm new passphrase"), confirmPass),
      ),
      el("div", { class: "actions" }, changeButton),
      changeFeedback,
    );
  }

  const dangerSlot = el("div", { class: "slot" });
  if (!isDesktop()) {
    const confirmation = el("input", {
      name: "erase",
      placeholder: 'type ERASE',
      autocomplete: "off",
      spellcheck: "false",
      "aria-label": "Type ERASE to confirm",
    });
    const erase = el("button", { class: "button danger", type: "button" }, "Erase this vault");
    erase.addEventListener("click", () => {
      if (confirmation.value.trim() !== "ERASE") {
        dangerSlot.append(
          el("p", { class: "feedback", "data-tone": "error" }, "Type ERASE to confirm."),
        );
        return;
      }
      localStorage.removeItem(VAULT_KEY);
      location.reload();
    });
    dangerSlot.append(
      el(
        "p",
        { class: "card-note" },
        "Erasing deletes the encrypted vault from this browser. Without a passphrase or a recovery kit, every note and issuer key in it is gone for good.",
      ),
      el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Confirmation"), confirmation)),
      el("div", { class: "actions" }, erase),
    );
  } else {
    dangerSlot.append(
      el(
        "p",
        { class: "card-note" },
        "The stored vault can only be erased from the unlock screen, where the keychain key that no longer fits is offered for reset.",
      ),
    );
  }

  const profilesSlot = el("div", { class: "slot" });
  if (custodyInstalled()) {
    const paint = (): void => {
      const active = activeProfile();
      const list = el("ul", { class: "notes" });
      for (const name of profileNames()) {
        const isActive = name === active;
        const label = profileLabel(name);
        const use = el(
          "button",
          { class: "copy", type: "button", "aria-label": `Switch to ${label}` },
          "switch",
        );
        use.disabled = isActive;
        use.addEventListener("click", () => {
          if (switchProfile(name)) location.reload();
        });
        const remove = el(
          "button",
          { class: "copy danger", type: "button", "aria-label": `Delete ${label}` },
          "remove",
        );
        remove.disabled = isActive;
        // Deletion is irreversible and the vault has no undo: arm it first.
        arm(remove, () => {
          if (deleteProfile(name)) paint();
        }, "confirm delete");
        list.append(
          el(
            "li",
            { class: "note-row" },
            el("span", { class: "grow" }, isActive ? `${label} · active` : label),
            use,
            remove,
          ),
        );
      }
      const note = el("p", { class: "feedback", "aria-live": "polite" });
      const add = el("button", { class: "button ghost", type: "button" }, "Create account");
      add.addEventListener("click", () => {
        if (createAccount() === null) {
          note.textContent = "Could not open another account.";
          note.dataset.tone = "error";
          return;
        }
        location.reload();
      });
      profilesSlot.replaceChildren(
        list,
        el(
          "p",
          { class: "card-note" },
          "Every account lives in the same encrypted vault and travels together in the recovery kit. Deleting an account without a kit is permanent.",
        ),
        el("div", { class: "actions" }, add),
        note,
      );
    };
    paint();
  } else {
    profilesSlot.append(
      el("p", { class: "card-note" }, "Unlock the vault to keep more than one account."),
    );
  }

  const watchSlot = el("div", { class: "slot" });
  const watchAccount = loadWatchAccount();
  if (watchAccount) {
    watchSlot.append(
      el(
        "dl",
        { class: "stats" },
        el("div", { class: "pair" }, el("dt", {}, "view key"), el("dd", {}, shortHex(watchAccount.view_key))),
        el("div", { class: "pair" }, el("dt", {}, "address view"), el("dd", {}, shortHex(watchAccount.address.view_pk))),
        el("div", { class: "pair" }, el("dt", {}, "spend key"), el("dd", {}, shortHex(watchAccount.address.spend_pk))),
      ),
      el(
        "p",
        { class: "card-note" },
        "Read-only: this profile can follow that address but not spend from it. Replace it from the Wallet screen's unlock card.",
      ),
    );
  } else {
    watchSlot.append(
      el(
        "p",
        { class: "card-note" },
        "No watch account in this profile. Add one from the Wallet screen's unlock card.",
      ),
    );
  }

  root.append(
    screenHead(
      "Settings",
      "Make it yours",
      "How long the vault stays open, what the screens show, which node they dial, and how to recover it.",
    ),
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Vault & privacy"),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Auto-lock after"), idle),
        el("label", { class: "field-check" }, lockOnHide, el("span", {}, "Lock when the window is hidden")),
        el("label", { class: "field-check" }, hideBalances, el("span", {}, "Hide amounts (Home and Wallet)")),
      ),
      el("div", { class: "actions" }, privacySave),
      privacyFeedback,
    ),
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Node"),
      el(
        "p",
        { class: "card-note" },
        "Where every screen reads the chain from. Leave the endpoint empty to use this build's default. A remote node should be https; the token goes to your keychain on the desktop and lives only for the session in a browser.",
      ),
      el(
        "div",
        { class: "form-row" },
        el("label", { class: "field" }, el("span", {}, "Endpoint"), endpoint),
        el("label", { class: "field" }, el("span", {}, "Transport"), transport),
      ),
      el("div", { class: "form-row" }, el("label", { class: "field" }, el("span", {}, "Bearer token"), token)),
      el("div", { class: "actions" }, save, test),
      feedback,
      testSlot,
      processSlot,
    ),
    el("section", { class: "card" }, el("h2", {}, "Accounts"), profilesSlot),
    el("section", { class: "card" }, el("h2", {}, "Watch-only"), watchSlot),
    el("section", { class: "card" }, el("h2", {}, "Recovery"), exportSlot),
    ...(isDesktop()
      ? []
      : [el("section", { class: "card form" }, el("h2", {}, "Passphrase"), passphraseSlot)]),
    el(
      "section",
      { class: "card" },
      el("h2", {}, "Learn"),
      el(
        "p",
        { class: "card-note" },
        "The reference page: what drypt, dryptographi and drypto mean, the water cycle the network follows, the three pools, and the whole glossary.",
      ),
      el(
        "a",
        { class: "quiet-link", href: "#/learn" },
        "Open Learn",
        el("span", { "aria-hidden": "true" }, " →"),
      ),
    ),
    el("section", { class: "card" }, el("h2", {}, "Danger zone"), dangerSlot),
  );
  return () => {};
}
