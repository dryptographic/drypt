import {
  activeProfile,
  createProfile,
  custodyInstalled,
  deleteProfile,
  profileNames,
  readVaultRecord,
  switchProfile,
  VAULT_KEY,
} from "../custody.ts";
import { isDesktop, nodeStart, nodeStatus, nodeStop, nodeToken, setNodeEndpoint } from "../desktop.ts";
import { shortHex } from "../format.ts";
import { loadWatchAccount } from "../watch.ts";
import { fetchHealth, nodeEndpoint, setAuthToken, setEndpoint, setTransport } from "../rpc.ts";
import { IDLE_CHOICES, loadSettings, saveSettings, type PortalSettings } from "../settings.ts";
import { el, message, nodeProblem, problem, screenHead } from "../ui.ts";

/**
 * Settings: the vault's lock behavior, what the app shows, where it dials,
 * a recovery kit, and the one irreversible action.
 *
 * Every change is explicit - nothing applies until Save - and the node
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
    placeholder: nodeEndpoint() || "the dev proxy",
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
    value: current.nodeToken,
  });

  function collect(): PortalSettings {
    return {
      idleMinutes: Number(idle.value),
      lockOnHide: lockOnHide.checked,
      hideBalances: hideBalances.checked,
      nodeEndpoint: endpoint.value.trim().replace(/\/+$/, ""),
      transport: transport.value === "wasm" ? "wasm" : "http",
      nodeToken: token.value.trim(),
    };
  }

  const save = el("button", { class: "button", type: "button" }, "Save settings");
  save.addEventListener("click", () => {
    void (async () => {
      save.disabled = true;
      try {
        const next = saveSettings(collect());
        setEndpoint(next.nodeEndpoint);
        setTransport(next.transport);
        setAuthToken(next.nodeToken);
        if (isDesktop()) {
          const stored = await setNodeEndpoint(next.nodeEndpoint);
          if (stored === null && next.nodeEndpoint) {
            throw new Error("The shell did not accept the node endpoint.");
          }
        }
        feedback.textContent = "Saved. Lock behavior and the node apply immediately.";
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
        const health = await fetchHealth();
        testSlot.replaceChildren(
          el(
            "p",
            { class: "feedback" },
            `Answering · ${health.protocol || "no protocol advertised"} · API ${health.api}`,
          ),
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
        "This vault is sealed with the master key in your keychain, and that key is the recovery root. A recovery kit cannot open it on another machine - keep the keychain (and its login) backed up instead.",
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
      const kit = {
        version: 1,
        kind: "drypt-recovery",
        exportedAt: new Date().toISOString(),
        vault: record,
      };
      const blob = new Blob([JSON.stringify(kit, null, 2)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const link = el("a", { href: url, download: `drypt-recovery-${new Date().toISOString().slice(0, 10)}.json` });
      link.click();
      URL.revokeObjectURL(url);
      exportSlot.replaceChildren(
        el("p", { class: "feedback" }, "Kit downloaded. It is only as safe - and as useful - as your passphrase."),
      );
    });
    exportSlot.append(
      el(
        "p",
        { class: "card-note" },
        "The kit is the encrypted vault itself: keep it somewhere durable. Restoring it needs the same passphrase, and the passphrase alone is not enough without it.",
      ),
      el("div", { class: "actions" }, exportButton),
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
        const use = el(
          "button",
          { class: "copy", type: "button", "aria-label": `Switch to ${name}` },
          "switch",
        );
        use.disabled = isActive;
        use.addEventListener("click", () => {
          if (switchProfile(name)) location.reload();
        });
        const remove = el(
          "button",
          { class: "copy", type: "button", "aria-label": `Delete ${name}` },
          "remove",
        );
        remove.disabled = isActive;
        remove.addEventListener("click", () => {
          if (deleteProfile(name)) paint();
        });
        list.append(
          el(
            "li",
            { class: "note-row" },
            el("span", { class: "grow" }, isActive ? `${name} · active` : name),
            use,
            remove,
          ),
        );
      }
      const nameInput = el("input", {
        name: "profile",
        placeholder: "Treasury",
        autocomplete: "off",
        "aria-label": "New profile name",
      });
      const note = el("p", { class: "feedback", "aria-live": "polite" });
      const add = el("button", { class: "button ghost", type: "button" }, "Create profile");
      add.addEventListener("click", () => {
        if (!createProfile(nameInput.value)) {
          note.textContent = "A profile needs a unique name of 1 to 32 characters.";
          note.dataset.tone = "error";
          return;
        }
        location.reload();
      });
      profilesSlot.replaceChildren(
        list,
        el(
          "div",
          { class: "form-row" },
          el("label", { class: "field" }, el("span", {}, "New profile"), nameInput),
        ),
        el("div", { class: "actions" }, add),
        note,
      );
    };
    paint();
  } else {
    profilesSlot.append(
      el("p", { class: "card-note" }, "Unlock the vault to keep more than one profile."),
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
    ),
    el(
      "section",
      { class: "card form" },
      el("h2", {}, "Node"),
      el(
        "p",
        { class: "card-note" },
        "Where every screen reads the chain from. Leave the endpoint empty to use this build's default. A remote node should be https; the token is stored on this device.",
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
    el("section", { class: "card" }, el("h2", {}, "Profiles"), profilesSlot),
    el("section", { class: "card" }, el("h2", {}, "Watch-only"), watchSlot),
    el("section", { class: "card" }, el("h2", {}, "Recovery"), exportSlot),
    el("section", { class: "card" }, el("h2", {}, "Danger zone"), dangerSlot),
  );
  return () => {};
}
