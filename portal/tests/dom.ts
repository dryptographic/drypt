/**
 * A real DOM for the screen tests.
 *
 * happy-dom supplies the browser objects the screens build against; `fetch`
 * is stubbed per route, so a test can fail one node surface and watch what the
 * screen does about it. Nothing here touches the network, a keychain or wasm.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import { Window } from "happy-dom";

/** One stubbed answer: an HTTP status and the JSON body. */
export type Answer = { status?: number; json: unknown };

/** A route reads the request body and answers, or misses with `undefined`. */
export type Route = (body: unknown) => Answer | undefined;

export type Harness = {
  window: Window;
  document: Document;
  /** Answers requests by path with the route table; anything else is a 404. */
  serve(routes: Record<string, Route>): void;
  /** Lets pending requests, renders and timers settle. */
  flush(): Promise<void>;
  /** Restores every global this harness replaced. */
  cleanup(): void;
};

/** The browser globals the screens read directly (not `window.`-qualified). */
const BROWSER_GLOBALS = [
  "window",
  "document",
  "location",
  "history",
  "navigator",
  "localStorage",
  "sessionStorage",
  "HTMLElement",
  "HTMLInputElement",
  "HTMLButtonElement",
  "HTMLAnchorElement",
  "HTMLSelectElement",
  "HTMLImageElement",
  "HTMLFormElement",
  "Element",
  "Node",
  "Event",
  "CustomEvent",
  "KeyboardEvent",
  "MouseEvent",
  "InputEvent",
  "requestAnimationFrame",
  "cancelAnimationFrame",
] as const;

/**
 * Installs a fresh DOM as the global environment and returns the harness.
 * Call `cleanup()` in a `finally` so one test cannot leak into the next.
 */
export function install(): Harness {
  const window = new Window({ url: "http://localhost/" });
  const saved = new Map<string, PropertyDescriptor | undefined>();
  for (const name of BROWSER_GLOBALS) {
    saved.set(name, Object.getOwnPropertyDescriptor(globalThis, name));
    const value = (window as unknown as Record<string, unknown>)[name];
    Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
  }
  const realFetch = globalThis.fetch;

  return {
    window,
    document: window.document as unknown as Document,

    serve(routes) {
      globalThis.fetch = (async (
        input: string | URL | Request,
        init?: RequestInit,
      ): Promise<Response> => {
        const url =
          typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
        const path = new URL(url, "http://localhost").pathname;
        const body =
          typeof init?.body === "string" ? (JSON.parse(init.body) as unknown) : null;
        const answer = routes[path]?.(body);
        if (!answer) {
          return new Response(
            JSON.stringify({ error: { code: -1, message: `no stub for ${path}` } }),
            { status: 404, headers: { "content-type": "application/json" } },
          );
        }
        return new Response(JSON.stringify(answer.json), {
          status: answer.status ?? 200,
          headers: { "content-type": "application/json" },
        });
      }) as typeof fetch;
    },

    async flush() {
      // Requests resolve as microtasks; renders and screen timers as macrotasks.
      for (let round = 0; round < 10; round += 1) {
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
    },

    cleanup() {
      globalThis.fetch = realFetch;
      for (const [name, descriptor] of saved) {
        if (descriptor) Object.defineProperty(globalThis, name, descriptor);
        else Reflect.deleteProperty(globalThis, name);
      }
      window.happyDOM.close();
    },
  };
}
