# drypt public testnet

One network, one chain id, a fixed set of validators, and seed nodes that
anyone can follow. This is a **testnet**: it has no finality and no reorg, so a
branch once followed is kept. Read [`docs/network.md`](../../docs/network.md)
before trusting it with anything.

## 1. Build

```sh
cargo build --release -p drypt-cli
install -m 0755 target/release/drypt /usr/local/bin/drypt
```

## 2. Keys

```sh
drypt producer
# seed  6f1c…  (secret: signs every block this validator produces)
# key   9b02…  (public: goes in every node's --producer)
```

Every validator's key is listed on every node (`--producer KEY`, once per
validator); turns rotate in the sorted order of those keys. Keep the seed in
`/etc/drypt/node.env`, owned by root with mode `0600`.

## 3. Configure

```sh
install -d -o drypt -g drypt -m 0700 /var/lib/drypt
install -d -m 0755 /etc/drypt
cat >/etc/drypt/node.env <<'ENV'
# Leave unset on a public node: the API is meant to be open.
# DRYPT_SERVE_TOKEN=
DRYPT_PRODUCER_SEED=<this validator's seed>
DRYPT_PRODUCER_KEY=<this validator's verifying key>
ENV
chmod 0600 /etc/drypt/node.env
```

A **seed node** runs the same unit without a producer seed or key, and with
only `--p2p` published: seeds serve blocks, they never produce them. A seed
must not list itself in `--seed` (it would dial itself): give each seed the
other seeds, or none, and let peer exchange fill the book.

## 4. Run

```sh
install -m 0644 deploy/testnet/drypt-node.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now drypt-node
systemctl status drypt-node
```

TLS terminates at Caddy (`/etc/caddy/Caddyfile` from `deploy/testnet/Caddyfile`);
the node itself listens on loopback only.

## 5. DNS seeds

Point `seed1.drypt.network` and `seed2.drypt.network` (A/AAAA) at the seed
nodes. Every follower resolves them at start, and peers exchange the addresses
they know, so the list does not have to be complete.

## 6. Firewall

| Port | Service | Exposure |
| ---- | ------- | -------- |
| 8788/tcp | P2P | public (every node) |
| 8787/tcp | HTTP API | loopback only |
| 443/tcp | Caddy | public |

## 7. Verify

```sh
curl -s https://node.drypt.network/health
# {"status":"ok","protocol":"drypt/1","api":1,"chain_id":"…"}

curl -s https://node.drypt.network/rpc \
  -d '{"method":"status"}'
# {"status":{…,"height":N,…}}   and N grows as validators produce

# A follower with a data dir catches up from a seed:
drypt serve 127.0.0.1:9000 --data-dir /tmp/follower \
  --chain-id testnet --seed seed1.drypt.network:8788
```

A node with the wrong `--chain-id` refuses a peer's blocks (the handshake
drops the link) instead of merging two chains.

## 8. Backups and monitoring

The chain is the data directory: `blocks.jsonl` (append-only, every block) and
`sandbox.jsonl` (the asset, pool and directory sandboxes), plus `peers.txt`
(disposable). Back up `/var/lib/drypt`; on open every block is re-validated, so
a torn tail is dropped and a bad block is reported, never skipped.

Monitor `/health` and the `status` height with any uptime checker; the unit
restarts on failure.

## 9. Security posture

- **The HTTP API is open on a public testnet.** Anyone may submit notes,
  nullifiers and mint records. Block *production* is gated by the producer set;
  note submission is permissionless by design, because the node cannot link a
  note to its owner.
- Set `DRYPT_SERVE_TOKEN` for any node that is not meant to be public.
- **The P2P port is unauthenticated.** Any peer may connect, announce and serve
  blocks; the chain id, the producer seal and the node's own validation decide
  what is applied. A peer can still withhold blocks or serve a competing
  branch: fork choice has no finality yet.
