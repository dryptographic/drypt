/**
 * The header's node chip: one glance at whether the node answers, and a
 * popover with the endpoint it dialed, the last error, Retry, and: in the
 * desktop shell: the sidecar's log tail.
 *
 * Like the Cloud screen it refreshes on a self-scheduling timeout and only
 * touches the DOM when a value actually changed, so a dead node does not
 * flicker the header every few seconds.
 */

import { isDesktop, nodeLog, nodeStart, nodeStatus, nodeStop, nodeToken } from "./desktop";
import { fetchHealth, fetchStatus, NODE_API, NodeError, nodeEndpoint, setAuthToken } from "./rpc";
import { shortHex } from "./format";
import { el, message } from "./ui";
import { PROTOCOL_VERSION } from "./wire";

const POLL_MS = 10_000;
const OFFLINE_POLL_MS = 5_000;
const LOG_LINES = 60;

type Phase = "connecting" | "online" | "degraded" | "offline";

type View = {
  phase: Phase;
  height: number | null;
  /** The height a quorum finalized, when the node reports one. */
  finalized: number | null;
  endpoint: string;
  protocol: string;
  /** The node's network, short-hex; empty when it does not say. */
  chain: string;
  error: string | null;
  /** Whether this app owns the node process (desktop shell only). */
  managed: boolean;
  /** Whether the shell is bringing a node up right now. */
  starting: boolean;
};

export function mountNodeStatus(host: HTMLElement): () => void {
  // Only the phase lives in the live region: the height changes on every new
  // block, and announcing it would make the header chatter. The summary's
  // accessible name is its text, so both stay readable on focus.
  const phaseText = el("span", { "aria-live": "polite" }, "connecting");
  const heightText = el("span", { class: "node-height" });
  const chip = el("span", { class: "chip idle node-chip" }, phaseText, heightText);
  const endpointLine = el("code", { class: "node-endpoint" }, "…");
  const protocolLine = el("span", { class: "node-protocol" });
  const chainLine = el("code", { class: "node-endpoint" }, "not advertised");
  const errorLine = el("p", { class: "node-error" });
  errorLine.hidden = true;
  const refreshButton = el("button", { class: "button ghost", type: "button" }, "Refresh");
  const startButton = el("button", { class: "button ghost", type: "button" }, "Start node");
  const stopButton = el("button", { class: "button ghost", type: "button" }, "Stop node");
  const controls = el("div", { class: "actions" }, refreshButton);
  if (isDesktop()) controls.append(startButton, stopButton);
  const logBlock = el("pre", { class: "node-log", "aria-label": "Node log" });
  const logWrap = el(
    "div",
    { class: "node-log-wrap" },
    el("p", { class: "node-label" }, "Node log"),
    logBlock,
  );
  logWrap.hidden = true;

  const panel = el(
    "div",
    { class: "node-panel" },
    el(
      "div",
      { class: "node-row" },
      el("span", { class: "node-label" }, "Endpoint"),
      endpointLine,
    ),
    el("div", { class: "node-row" }, el("span", { class: "node-label" }, "Protocol"), protocolLine),
    el("div", { class: "node-row" }, el("span", { class: "node-label" }, "Network"), chainLine),
    errorLine,
    controls,
    logWrap,
  );

  const details = el(
    "details",
    { class: "node-status" },
    el("summary", {}, chip),
    panel,
  );
  host.append(details);

  let view: View = {
    phase: "connecting",
    height: null,
    finalized: null,
    endpoint: "",
    protocol: "",
    chain: "",
    error: null,
    managed: false,
    starting: false,
  };
  let timer: number | null = null;
  let busy = false;
  let disposed = false;

  function schedule(wait: number): void {
    if (disposed) return;
    timer = window.setTimeout(() => {
      timer = null;
      if (document.hidden) {
        schedule(wait);
        return;
      }
      void refresh();
    }, wait);
  }

  function paint(next: View): void {
    view = next;
    if (phaseText.textContent !== next.phase) phaseText.textContent = next.phase;
    const height =
      next.phase === "online" && next.height !== null
        ? ` · height ${next.height}${next.finalized !== null ? ` · finalized ${next.finalized}` : ""}`
        : "";
    if (heightText.textContent !== height) heightText.textContent = height;
    if (chip.dataset.phase !== next.phase) {
      chip.dataset.phase = next.phase;
      chip.className = `chip node-chip ${
        next.phase === "online"
          ? "ok"
          : next.phase === "degraded"
            ? "warn"
            : next.phase === "offline"
              ? "danger"
              : "idle"
      }`;
    }
    const endpoint = next.endpoint || "the node this build talks to";
    if (endpointLine.textContent !== endpoint) endpointLine.textContent = endpoint;
    const protocol = next.protocol || "not advertised";
    if (protocolLine.textContent !== protocol) protocolLine.textContent = protocol;
    const chain = next.chain ? shortHex(next.chain) : "not advertised";
    if (chainLine.textContent !== chain) chainLine.textContent = chain;
    const error = next.error ?? "";
    if (errorLine.textContent !== error) errorLine.textContent = error;
    errorLine.hidden = error.length === 0;
    startButton.disabled = next.starting;
    stopButton.disabled = !next.managed;
    if (details.open) void refreshLog();
  }

  async function refresh(): Promise<void> {
    if (busy || disposed) return;
    busy = true;
    if (timer !== null) {
      window.clearTimeout(timer);
      timer = null;
    }
    const shell = isDesktop() ? await nodeStatus() : null;
    try {
      const health = await fetchHealth();
      if (health.status !== "ok") {
        throw new NodeError(
          nodeEndpoint(),
          `This node is not healthy (status ${health.status || "missing"}). Restart it with the app's own binary.`,
        );
      }
      if (health.protocol !== PROTOCOL_VERSION) {
        throw new NodeError(
          nodeEndpoint(),
          `This node speaks ${health.protocol || "no protocol"}, this app needs ${PROTOCOL_VERSION}. Restart it with the app's own binary.`,
        );
      }
      if (health.api < NODE_API) {
        throw new NodeError(
          nodeEndpoint(),
          `This node is an older drypt build (API ${health.api}, this app needs ${NODE_API}). Restart it with the app's own binary.`,
        );
      }
      let height: number | null = null;
      let finalized: number | null = null;
      let degraded: string | null = null;
      try {
        const status = await fetchStatus();
        height = status.height;
        finalized = status.finalized_height;
      } catch (error) {
        // /health answered but the contract did not: a stale bearer token or a
        // half-started node. The chip must not say "online" while every screen
        // fails, so the reason is carried into the panel.
        degraded = message(error);
      }
      paint({
        phase: degraded === null ? "online" : "degraded",
        height,
        finalized,
        endpoint: shell?.endpoint ?? nodeEndpoint(),
        protocol: health.protocol,
        chain: health.chain_id,
        error: degraded,
        managed: shell?.running ?? false,
        starting: shell?.starting ?? false,
      });
    } catch (error) {
      paint({
        phase: shell?.starting ? "connecting" : "offline",
        height: null,
        finalized: null,
        endpoint: shell?.endpoint ?? (error instanceof NodeError ? error.endpoint : nodeEndpoint()),
        protocol: "",
        chain: "",
        error: shell?.error ?? message(error),
        managed: shell?.running ?? false,
        starting: shell?.starting ?? false,
      });
    } finally {
      busy = false;
    }
    schedule(view.phase === "online" ? POLL_MS : OFFLINE_POLL_MS);
  }

  async function refreshLog(): Promise<void> {
    if (!isDesktop()) return;
    logWrap.hidden = false;
    const lines = await nodeLog(LOG_LINES);
    const text = lines.length > 0 ? lines.join("\n") : "The node has not written anything yet.";
    if (logBlock.textContent !== text) {
      logBlock.textContent = text;
      logBlock.scrollTop = logBlock.scrollHeight;
    }
  }

  refreshButton.addEventListener("click", () => void refresh());

  startButton.addEventListener("click", () => {
    startButton.disabled = true;
    void (async () => {
      await nodeStart();
      // A respawned sidecar gets a fresh per-launch token; the one from
      // boot would answer 401 on every call. Null means "no new token"
      // (the node was already running), so the old one must survive.
      const token = await nodeToken();
      if (token !== null) setAuthToken(token);
      await refresh();
    })();
  });

  stopButton.addEventListener("click", () => {
    stopButton.disabled = true;
    void (async () => {
      // The token belonged to the process that just went down; keeping it
      // would send a dead credential on the next call.
      if (await nodeStop()) setAuthToken("");
      await refresh();
    })();
  });

  details.addEventListener("toggle", () => {
    if (details.open) void refreshLog();
  });

  // A `<details>` popover closes on nothing by itself: Escape and a click
  // outside are the contract every other popover in the app should keep.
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

  void refresh();
  return () => {
    disposed = true;
    document.removeEventListener("keydown", onKeydown);
    document.removeEventListener("pointerdown", onPointerDown);
    if (timer !== null) {
      window.clearTimeout(timer);
      timer = null;
    }
  };
}
