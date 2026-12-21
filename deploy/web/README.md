# The drypt web portal

The portal is already a web app (`portal/`, Vite + TypeScript). Deploying it is
a static build plus a node to talk to. There are two honest topologies; the
first is the one to use for launch.

## Which surface is the product

The web portal is the product; the desktop app is one shell around the same
`portal/dist` (it adds the OS keychain, a bundled node sidecar and window
chrome). Build and ship the portal first; it is the only surface a phone or a
second machine can open; and treat the desktop build as packaging, not a
separate app. Nothing in `portal/src` requires Tauri: `isDesktop()` is false in
a browser and every shell command degrades to a no-op (`portal/src/desktop.ts`).

## 1. One origin (recommended)

Caddy serves the built portal and reverse-proxies `/rpc`, `/vault`, `/amm`,
`/staking`, `/asset`, `/directory` and `/health` to `drypt serve` on loopback.
The browser sees one origin, so:

- no CORS configuration is needed at all;
- the bundle embeds no bearer token (a token in a public bundle is not secret);
- there is one TLS certificate and one hostname to reason about.

```sh
# Build for same-origin use: an empty endpoint means relative requests.
VITE_DRYPT_ENDPOINT= pnpm -C portal build

# The API host owns the directory; Caddy reads the rest.
install -d -m 0755 /var/www/drypt/portal
rsync -a --delete portal/dist/ /var/www/drypt/portal/

install -m 0644 deploy/web/Caddyfile /etc/caddy/Caddyfile
systemctl reload caddy
```

The node is the testnet unit in [`deploy/testnet/`](../testnet/README.md): it
listens on `127.0.0.1:8787`, publishes P2P on `8788`, and keeps its chain in
`/var/lib/drypt`. Caddy is the only public listener.

Verify:

```sh
curl -s https://portal.drypt.network/health
curl -s https://portal.drypt.network/rpc -H 'Content-Type: application/json' -d '{"method":"status"}'
```

## 2. Split origin (static host plus a remote node)

If the page and the node live on different hostnames, two things are required:

1. Build the portal against the node:
   `VITE_DRYPT_ENDPOINT=https://node.example pnpm -C portal build`.
2. Let that exact origin call the node:
   `drypt serve ... --cors-origin https://portal.example` (or
   `DRYPT_CORS_ORIGINS=https://portal.example,https://staging.example`).

The allowlist is never a wildcard: the origin is echoed only on an exact,
case-insensitive match, and a foreign preflight is refused with 403. Serve both
hosts over TLS; a browser will not mix an `https` page with an `http` node.

## What this is not

This is a **public testnet** deployment. The node API is open by design: anyone
may submit notes, nullifiers and mint records, and production is gated by the
producer set, not by the API. The chain has no finality yet
([`docs/network.md`](../../docs/network.md)). The portal is unaudited devnet
software: read the manifest before calling it money.
