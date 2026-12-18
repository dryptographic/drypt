# Examples

Runnable code, not snippets. The Rust examples are Cargo targets, so
`cargo test --workspace` and clippy compile them on every run: they cannot rot
silently.

## Rust: a note's round trip

```sh
cargo run -p drypt-wallet --example note_roundtrip
```

Seals a note to a recipient, reads it with the view key alone, then derives the
commitment and the nullifier that spend it, and shows that a stranger learns
nothing. Source: `crates/drypt-wallet/examples/note_roundtrip.rs`.

## Rust: a pool's lifecycle

```sh
cargo run -p drypt-amm --example pool_lifecycle
```

Opens a constant-product pool, quotes and executes a swap, proves a refused
swap moves nothing, then burns every share. Source:
`crates/drypt-amm/examples/pool_lifecycle.rs`.

## Shell: the protocol in one command

```sh
cargo run -p drypt-cli -- demo
```

Every step prints real sizes and real verifications. Pass a phrase
(`drypt demo "your words here"`) to make the run deterministic.

## Shell: a node and the wire contract

```sh
cargo run -p drypt-cli -- serve --data-dir ./node-data
```

In a second shell:

```sh
curl -s http://127.0.0.1:8787/health
curl -s http://127.0.0.1:8787/rpc -d '{"method":"status"}'
curl -s http://127.0.0.1:8787/rpc -d '{"method":"blocks","from":0,"count":8}'
```

`--data-dir` makes the chain durable: `blocks.log` and `sandbox.jsonl` are
replayed at boot.

## Shell: the portal

```sh
pnpm install
scripts/dev.sh
```

The script builds the node, serves it on `:8788` and starts Vite on `:5173`.

More: `AGENT.md` for the repository layout and `README.md` for the product.
