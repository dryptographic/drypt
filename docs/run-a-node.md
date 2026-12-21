# Running a drypt node

A drypt node is a Rust binary with one data directory. It validates and serves
the chain, indexes commitments and nullifiers, answers the JSON contract, and
(given `--p2p`) syncs with peers. It does not need a GPU, a database, or an
account.

There are two roles, and they have different needs:

- **Follower / seed**: serves blocks and peers, never produces. This is the
  role that makes the network alive, and it can run anywhere with an outbound
  connection.
- **Producer**: one of the validator set; it seals blocks in its turn. Its
  seed is a secret and belongs in `/etc/drypt/node.env` (mode 0600), never in a
  shell history.

## An old laptop is enough to start

Honest minimum: a 64-bit machine with a few hundred MB of RAM and disk that
grows with `blocks.log`. The node is single-threaded per connection and the
chain is small today. An old laptop is a legitimate kickoff node, with three
real caveats:

| | Old laptop | VPS |
| --- | --- | --- |
| Cost | already paid for | ~$5-20/month |
| Uptime | sleeps, lid closes, power cuts | always on |
| Address | home NAT, often no public IPv4 | public IPv4 |
| Authority | you hold it | a provider does |
| Best role | follower, or seed behind a tunnel | seed or producer |

A seed node needs a stable, publicly reachable `8788/tcp`. Many home
connections are behind CGNAT and cannot accept inbound peers; a follower can
still dial out and sync, but it cannot be a seed. If the laptop is the
kickoff, disable sleep, keep it wired, and either get a public port or accept
that it is a follower. The desktop app is also a node; it just is not always
on.

## Setup

The testnet runbook is [`deploy/testnet/README.md`](../deploy/testnet/README.md).
In short:

```sh
cargo build --release -p drypt-cli
install -m 0755 target/release/drypt /usr/local/bin/drypt

# A follower/seed: no producer key, publish only P2P.
drypt serve 127.0.0.1:8787 \
  --data-dir /var/lib/drypt \
  --chain-id testnet \
  --p2p 0.0.0.0:8788 \
  --seed seed1.drypt.network:8788 \
  --seed seed2.drypt.network:8788
```

Use the systemd unit for anything long-lived; it runs as an unprivileged user
with `ProtectSystem=strict`, no capabilities and a private tmp.

## Running it without the app

The desktop shell starts its node as a sidecar and stops it when the app
quits; the node chip and Settings both offer Start/Stop. When you want the node
without the window, on a laptop where the webview's memory matters, the CLI
runs the same binary detached:

```sh
drypt node start          # 127.0.0.1:8787, data in ~/.drypt/node
drypt node start 127.0.0.1:9000 --data-dir /var/lib/drypt --chain-id testnet
```

`start` spawns `drypt serve` in its own process group (a closed terminal does
not stop it), writes `node.pid`, `node.addr` and `node.log` beside the chain,
and returns once `/health` answers. Later:

```sh
drypt node status         # exit 0 running · 3 stopped
drypt node logs --lines 80
drypt node stop
```

The desktop app treats a node already on its endpoint like any other node: if
it speaks the same API level and needs no bearer token, the app reuses it, so
`drypt node start` + the app is a working pair. Point both at the same chain
with `DRYPT_DATA_DIR` (or `--data-dir`). `stop` only ever signals the pid it
recorded; a pid that is no longer alive is detected and removed.

## Keeping it alive

- **Health**: `curl -s 127.0.0.1:8787/health` answers liveness, the protocol
  version, the API level and the chain id.
- **Progress**: `curl -s 127.0.0.1:8787/rpc -H 'Content-Type: application/json' -d '{"method":"status"}'` reports the
  height. A height that never moves means no producer turn, no peers, or a
  stalled validator set: the chain has no finality yet.
- **Peers**: the peer book is `peers.txt` beside the chain; it is disposable
  and rebuilt from seeds and peer exchange.
- **Backups**: the data directory *is* the chain. Copy `blocks.log` and
  `sandbox.jsonl`; every block is re-validated on open, so a torn tail is
  dropped and a corrupt middle is reported, never skipped.
- **Upgrades**: stop the unit, install the new binary, start it. A stored block
  that no longer applies is reported as corruption rather than silently
  skipped, so an incompatible downgrade fails loudly.

## Who pays for it

drypt has no token sale and no company above it
([`docs/dryptographi-manifest.md`](dryptographi-manifest.md), Articles 11-12),
so there is no protocol treasury that owes a node operator a VPS. That is a
feature of the trust model, not a funding plan. Realistic sources, in order of
what actually works early:

1. **The operator's own hardware.** The laptop you already own is the cheapest
   seed. This is the recommended kickoff.
2. **Grants and donations** to the drypt organisation, spent on shared seed
   infrastructure. This needs a legal recipient and public accounting.
3. **Sponsored infrastructure**: a university, a company or a community member
   donating a box or a VPS, disclosed as such.
4. **Many small nodes** instead of one big one: the network needs peers, not a
   data centre.

Do not expect the node to earn money: there is no staking reward in a fixed-set
devnet, and drypt's direction (note-backed stake) is not implemented. Run a node
because you want the network to exist, not for yield.

## Security posture

The HTTP API on a public testnet is open by design; anyone may submit notes,
nullifiers and mint records. Set `DRYPT_SERVE_TOKEN` for any node that is not
meant to be public. The P2P port is unauthenticated: peers may announce and
serve blocks, and the chain id, producer seal and local validation decide what
is applied. A peer can withhold blocks or serve a competing branch, because
fork choice has no finality yet.
