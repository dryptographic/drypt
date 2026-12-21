import { defineConfig, loadEnv } from "vite";
import pkg from "./package.json";

/*
 * In development the portal is same-origin with the Rust node: Vite forwards
 * /rpc, /vault, /amm, /staking, /asset, /directory and /health to `drypt serve`.
 * A built portal points at the node with VITE_DRYPT_ENDPOINT instead (the
 * server answers CORS).
 *
 * Set DRYPT_NODE to proxy somewhere other than the default (e.g. when another
 * node already holds 8787): DRYPT_NODE=http://127.0.0.1:8788 pnpm dev
 */
export default defineConfig(({ mode }) => {
  const node = loadEnv(mode, ".", "DRYPT_").DRYPT_NODE ?? "http://127.0.0.1:8787";
  return {
    define: { __APP_VERSION__: JSON.stringify(pkg.version) },
    server: {
      port: 5173,
      proxy: {
        "/rpc": node,
        "/vault": node,
        "/amm": node,
        "/staking": node,
        "/asset": node,
        "/directory": node,
        "/health": node,
      },
    },
  };
});
