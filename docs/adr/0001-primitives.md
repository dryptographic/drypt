# ADR 0001 - Post-quantum primitives

- Status: accepted (prototype, unaudited)
- Cited from `crates/drypt-ledger/src/lib.rs` as the rationale for the
  hash-agnostic ledger.

## Context

drypt is a monetary substrate meant to outlive the classical assumptions its
users start under. Every place a primitive is chosen - hashing the ledger
tree, sealing a note, signing a connector claim - the choice must stay secure
against an adversary holding a quantum computer, and it must be one the
protocol can change later without rewriting the data structures.

The workspace also has to run those primitives in a browser (`drypt-wasm`),
inside a Tauri shell, and in a Rust test suite that runs in seconds, so
"post-quantum" cannot mean "too slow to iterate on".

## Decision

### Hash: BLAKE3, domain-separated

`hash_parts(domain, parts)` (`crates/drypt-crypto/src/hash.rs:13`) is the one
hash entry point: it length-prefixes every part, so `["ab", "c"]` and
`["a", "bc"]` can never collide, and the domain is a protocol constant, never
user input. The ledger tree, the note protocol and the Bech32-style framing
between them all use distinct domain strings (`drypt/ledger/leaf/v0`,
`drypt/note/owner/v0`, ...).

BLAKE3 is fast enough that hashing is never the bottleneck: the benchmark
measures 673 MiB/s (`drypt bench`), and an MMR inclusion proof at 100,000
notes verifies in 4.4 µs.

The ledger does not name the hash at all. It consumes the `NodeHasher` trait
(`crates/drypt-ledger/src/lib.rs:25`), so the same state machine runs under a
future parameter set - a standardised PQ hash, or a different tree arity -
without a rewrite. `drypt-crypto` supplies `Blake3Hasher` in production; the
ledger's own tests use a non-cryptographic mixer to exercise the data
structure on its own.

### Key encapsulation: ML-KEM-768

Notes are sealed with ML-KEM-768 (`crates/drypt-crypto/src/pq.rs:66`), the
FIPS 203 parameter set. A note's view and spend keys are two independent KEM
keys (`drypt-note`'s `Address`), which is what gives the view/spend split: a
view-only holder can read amounts but cannot derive the owner tag or the
nullifier key.

ML-KEM-768 is the balance point: 1,184-byte public keys and 1,088-byte
ciphertexts keep a note's envelope small enough to copy as JSON by hand
(encapsulation 17 µs, decapsulation 23 µs in the benchmark), while retaining
the standardised security level. Keys are stored as 64-byte seeds and expanded
on use (`kem_keypair`), never as expanded decapsulation keys.

ML-KEM rejects invalid ciphertexts *implicitly*: decapsulation returns a
pseudo-random secret instead of an error. Callers must therefore prove a note
is theirs by matching the derived commitment, never by trusting that
`open` returned without an error. This is documented for the auditor as N10.

### Signatures: ML-DSA-65 with a context string

ML-DSA-65 (FIPS 204, `crates/drypt-crypto/src/pq.rs:99`) signs connector
claims and other attestations. Every signature is bound to the protocol by
`DSA_CONTEXT = b"drypt/mldsa/v0"`, so a signature made in drypt cannot be
replayed in another system that also uses ML-DSA. Signing is deterministic:
the same key and message always produce the same signature, which keeps test
vectors meaningful.

The cost is real and accepted: 1,952-byte verifying keys and 3,309-byte
signatures (verify 101 µs, sign 1.2 ms). Signatures appear at claim and
registration boundaries, not per note, so the size does not enter the hot
path.

### Research field: Goldilocks + FRI, not adopted

`crates/drypt-research` prototypes a range and amount-conservation proof over
the Goldilocks field with FRI. It is a measurement prototype (no
zero-knowledge masking, fixed parameters) and is deliberately **not** part of
the ledger: adoption is gated on the external audit. The measured numbers that
motivate continuing are in `docs/research-spikes.md`.

## Consequences

- Keys, ciphertexts and signatures are large by classical standards. Every
  interface that carries them (RPC, sealed-note JSON, connector claims) is
  designed around that: hex strings, explicit lengths, strict decoders.
- Seeds, not expanded keys, cross storage boundaries. `Debug` output is
  redacted and secret buffers are zeroized on drop.
- The protocol is pinned to standardised parameter sets (FIPS 203/204), so a
  library replacement does not change the wire format.
- The ledger can migrate its hash independently of the note protocol, because
  both go through traits rather than a concrete function.
- Nothing here is a substitute for the audit: these are the right shapes on
  production primitives, not a proof that the composition is secure.

## Alternatives considered

- **A pairing-friendly curve / classical signatures.** Rejected: a quantum
  adversary breaks them, and the point of the substrate is longevity.
- **SHA-256 for the tree.** Not rejected on security, but BLAKE3 is faster,
  available in every target we build for (including wasm), and the ledger's
  trait boundary makes the hash a swappable detail rather than an
  architectural commitment.
- **Larger KEM/DSA parameter sets.** Deferred: 768/65 keeps the wire small
  enough for hand-copyable notes. The traits allow a later upgrade without a
  format break if the threat model calls for it.
