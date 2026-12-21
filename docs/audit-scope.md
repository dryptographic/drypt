# Audit package: `drypt-crypto` and the stable-unit math

_Internal review 2026-12-10; re-grounded in loop sessions 7-8 and 15, and re-verified at HEAD in loop session 16. External auditor not yet engaged._

This is the brief for the external audit required before a launch decision. It
records what is in scope, the trust model, the invariants that must hold, what
the internal review already found and fixed, and the questions left open.
Audit findings should be filed against the invariants by ID.

## Snapshot

- Scope: `crates/drypt-crypto` (all of it) and `crates/drypt-stable` (all of it).
- The workspace is a git repository. The authoritative pin is
  `docs/audit-snapshot.sha256`: check out the commit that contains it and run
  `shasum -a 256 -c docs/audit-snapshot.sha256` (regenerate with the command
  under "How to reproduce"). Every in-scope source must match; the pin is
  self-contained, so it does not depend on which commit is current.
- The pin was refreshed on 2026-12-14: the previous pin was recorded at
  `55ff837` and later commits drifted two in-scope files. The whole delta is
  reproducible with
  `git diff 55ff837..HEAD -- Cargo.lock crates/drypt-crypto/src/lib.rs`:
  dependency edges in the lockfile and a test-only `draft()` call gaining its
  renounce argument. No in-scope crypto or stable logic changed, but an auditor
  should verify that diff rather than take this note for it.
- The pin was refreshed again on 2026-12-15: the 2026-12-14 pin at `8d498c7`
  predated the staking work. The whole delta is reproducible with
  `git diff 8d498c7..HEAD -- Cargo.lock Cargo.toml crates/drypt-crypto/tests/fuzz_decoders.rs crates/drypt-stable/src/lib.rs`:
  the `drypt-staking` crate joining the workspace (two lines in `Cargo.toml`,
  its dependency edges in `Cargo.lock`), a comment-only punctuation change in
  the crypto fuzz test, and a new exact `mul_div_rem` helper in the stable
  engine plus its test (a pure addition: no existing function changed). An
  auditor should verify that diff rather than take this note for it.
- The pin was refreshed on 2026-12-17: the workspace gained two crates
  (`drypt-oracle`, `drypt-governance`) and a dependency edge. The previous pin
  is at `8e1c365`, so the whole delta is reproducible with
  `git diff 8e1c365 -- Cargo.lock Cargo.toml`: workspace membership and
  dependency edges only. Every in-scope crypto and stable source still matches
  its previous hash, which `shasum -a 256 -c docs/audit-snapshot.sha256` shows
  directly. An auditor should verify that diff rather than take this note for
  it.
- The same day, the pin was refreshed once more after the commons wave. The
  previous pin is at `992560e`, so the whole delta is reproducible with
  `git diff 992560e -- Cargo.lock Cargo.toml crates/drypt-stable`: the
  `drypt-governance` crate joined the workspace and the stable engine gained
  governed risk parameters (`RISK_PARAMETERS`, `Margin`), with two doc
  comments reworded and no existing function removed. An auditor should
  verify that diff rather than take this note for it.
- The pin was refreshed on 2026-12-19 after the 360 audit found it stale on
  `Cargo.lock`: the previous pin's lockfile was taken at `ef25f28`, and three
  later commits added dependency edges only (`blake3` and `subtle` to
  `drypt-cli`, `drypt-amm` and `js-sys` to `drypt-node`). No in-scope source
  changed: `git diff --stat ef25f28..HEAD -- Cargo.toml crates/drypt-crypto
  crates/drypt-stable` is empty. The whole delta is reproducible with
  `git diff ef25f28..HEAD -- Cargo.lock`. An auditor should verify that diff
  rather than take this note for it. `portal/build-wasm.sh` now builds with
  `--locked`, so a wasm build can no longer rewrite the pinned lockfile.
- Gates, all run offline: `cargo test -p drypt-crypto -p drypt-stable` (43
  passed: crypto 14 + 4 known-answer vectors + 2 mutation-fuzz, stable 23), and
  `cargo clippy -p drypt-crypto -p drypt-stable --all-targets --no-deps --
  -D warnings` clean. The full workspace suite is the launch gate
  (`cargo test --workspace`): re-run 2026-12-11 with exit 0 across 32 test
  targets, 0 failures, and workspace-wide clippy `-D warnings` exit 0.

## Scope

In scope, line by line:

| Area | File | What to audit |
| --- | --- | --- |
| Hashing | `crates/drypt-crypto/src/hash.rs` | `hash_parts` framing, ledger domains, note hasher |
| PQ primitives | `crates/drypt-crypto/src/pq.rs` | seed handling, KEM trait impl, sign/verify (with the drypt context string) |
| Note sealing | `crates/drypt-crypto/src/seal.rs` | plaintext codec, payload key, AAD, seal, open, scan |
| Fixed-point math | `crates/drypt-stable/src/lib.rs` | `mul_div`, `full_mul`, `div_rem_256` |
| Risk parameters | same | `Params::validate`, `check_price` |
| Vaults | same | ratio, deposit, withdraw, mint, repay, close |
| Stability pool | same | deposit/withdraw/claim, liquidation distribution |
| Redemptions | same | `redeem` |

Out of scope for this audit, but part of the system: `drypt-note` (the protocol
shape the crypto crate implements), `drypt-ledger` (the append-only MMR), the
portal, the desktop shell, the consensus sequencer. Their own reviews are
separate.

## Assets and trust model

What an attacker wants, in order of value:

1. **Spend authority** over notes: the spend seed and the derived nullifier key
   (`drypt-note/src/lib.rs:149-167`).
2. **Privacy**: note amounts, `rho` and the asset id (`seal.rs:23-27`), and the link
   between an envelope and its owner.
3. **Backing**: vault collateral and the stable supply that claims it
   (`drypt-stable`).

Trusted components: the RustCrypto ML-KEM-768 / ML-DSA-65 implementations
(`ml-kem`, `ml-dsa`), `chacha20poly1305`, `blake3`, `getrandom` (OS RNG), and
`std` (`BTreeMap`, integer arithmetic). The engine is a pure state machine.

Explicitly **not** trusted: the price input. `drypt-stable` takes `price` from
the caller and validates only that it is non-zero and within `Params::max_price`
(`check_price`, `lib.rs:627-632`; called from `withdraw` `lib.rs:303`, `mint`
`lib.rs:327`, `liquidate` `lib.rs:448`, `redeem` `lib.rs:548` and `health`
`lib.rs:620`); an oracle is an external dependency and its correctness is out
of scope. Since 2026-12-17 a caller *can* present a verified feeder quorum
(`drypt-oracle`: signed quotes, distinct feeders, freshness, spread, median)
and the vault sandbox requires it when a feeder policy is configured
(`docs/adr/0013-quorum-prices.md`), but the engine itself still sees only a
number: the boundary is verified, the engine is not. The
engine also performs no authentication: callers must enforce that only an
owner can act on their vault. Both are deliberate, and both are boundaries an
auditor should probe.

Adversary: has network access to envelopes and payloads, may tamper with any
field, may choose arbitrary `price` and arbitrary operation order, and may hold
a view key without the spend key. Does not break the standardized primitives.

## Crypto invariants

| ID | Invariant | Where | Test |
| --- | --- | --- | --- |
| C1 | `hash_parts` is injective over `(domain, parts)`: length prefixes and domain length make `["ab","c"]` and `["a","bc"]` distinct | `hash_parts` | `framing_is_unambiguous`, `parts_order_matters` |
| C2 | Every protocol use has a unique constant domain string | `Blake3Hasher`, `DOMAIN_*` | `domains_separate` |
| C3 | The payload AEAD authenticates the **whole** envelope it travels with (`counter`, `view_ct`, `spend_ct`) | `associated_data` | `payload_authenticates_the_whole_envelope` |
| C4 | KEM public keys, ciphertexts and secret keys are length- and shape-validated before use; malformed input is an error, never a panic | `MlKem768Kem` | `ml_kem_rejects_malformed_inputs` |
| C5 | ML-DSA signing is deterministic for a given seed and message | `dsa_sign` | `signatures_are_deterministic` |
| C6 | A view-only holder can read the amount but cannot derive the owner tag or nullifier key | `scan`, `Envelope::view_secret` | `seal_open_scan_roundtrip`, `view_only_holder_reads_the_amount_but_cannot_open_owner_keys`; the protocol-shape case is `drypt-note/src/lib.rs:337` |
| C7 | Secret material is zeroized on drop (`Zeroizing` for shared secrets, seeds, key seeds) | seeds and shared secrets | reviewed, not testable |
| C8 | Malformed payloads (short, long, tampered) return `None`/`Err`, never panic | `decrypt_payload` | `malformed_envelopes_and_payloads_fail_closed_without_panicking` (every payload truncation, a long extension, and every single-byte flip in the payload, counter and both KEM ciphertexts); `plaintext_encoding_roundtrips` for the codec; and `mutated_notes_never_open_to_a_different_plaintext` + `plaintext_decode_accepts_exactly_the_canonical_length` (`tests/fuzz_decoders.rs`: seeded multi-byte corruption, bursts, arbitrary payload and ciphertext lengths; a scan or open that accepts a mutation must return the original plaintext) |

## Stable-unit invariants

| ID | Invariant | Where | Test |
| --- | --- | --- | --- |
| S1 | `total_debt` and `total_collateral` equal the sum over vaults after every operation; `Pool` equals the sum over depositors | bookkeeping fields | `assert_accounting`, `assert_pool_accounting` in every mutating test, and after every step of `random_operations_preserve_invariants_and_failure_is_atomic` |
| S2 | 256-bit fixed-point products are exact: `full_mul` is the true 256-bit product and `mul_div` the true floor quotient, or `None` on overflow | `mul_div`, `full_mul`, `div_rem_256` | `wad_math_is_exact`, `mul_div_handles_extremes`, `full_mul_matches_known_products`, `mul_div_matches_a_limb_reference` (differential against a 32-bit-limb schoolbook product, then `q * d + r == a * b` with `r < d` for the division) |
| S3 | Mint and withdraw leave the vault at or above `min_collateral_ratio` | `check_ratio` | `mint_respects_min_ratio`, `withdraw_cannot_break_ratio`; health re-checked after every successful mint/withdraw in the random test |
| S4 | Liquidation is only possible below `liquidation_ratio`, and the pool pays at most what the seized collateral is worth | `liquidate` | `liquidation_moves_debt_into_the_pool`, `price_crash_caps_the_pool_payout`; repayment/seizure bounds and exact pool deltas re-checked after every successful liquidation in the random test |
| S5 | Liquidation conserves bookkeeping: `pool.stable -= repayment`, `pool.collateral += seized`, each depositor burns and gains pro-rata with exact sums, totals move by the same amounts | `liquidate` distribution | `liquidation_is_partial_when_the_pool_is_small`, `liquidation_burns_and_credits_depositors_pro_rata`, `liquidation_rounding_is_exact_for_dust_stakes`; pool sums re-checked after every step of the random test |
| S6 | Redemption is atomic (an error changes nothing) and never burns more stable than the collateral is worth, net of fee | `redeem` | `redemption_never_burns_more_than_the_collateral_is_worth`, `redemption_handles_collateral_that_overflows_the_quotient`; value(burned) <= stable burned re-checked after every successful redemption in the random test |
| S7 | No unchecked subtraction can underflow: each is justified by a bookkeeping identity | `withdraw`, `repay`, `close`, `liquidate`, `redeem` | reviewed; S1 is the backstop; `random_operations_preserve_invariants_and_failure_is_atomic` exercises all operations with amounts near `u128::MAX` and asserts an error never mutates state |
| S8 | Parameter sets that would invert the risk ordering are rejected | `Params::validate` | `Params::validate` via `engine()` |

Rounding policy: every division floors. The ratio checks therefore
under-estimate collateral value, which is the conservative direction.

Known-answer vectors live in `crates/drypt-crypto/tests/vectors.rs`: hash
framing, note key derivation (`otpk`, seed, nullifier key, owner tag), a note
commitment and nullifier, and the deterministic ML-DSA-65 verifying key and
signature digests. A change to any protocol-visible value fails that file, and
the `v0` domain strings must then be bumped. ML-KEM has no KAT by design:
encapsulation is randomized.

## Findings from the internal review

### Fixed

- **F1 (crypto, high): The payload AAD did not bind `spend_ct`.**
  The old AAD authenticated only `counter ‖ view_ct` (the helper is now
  `associated_data`, `seal.rs:127-132`). The spend ciphertext
  determines the owner tag and the nullifier key, so an attacker could swap it
  for an encapsulation to their own key while the amount payload still
  authenticated; a view-only scan would accept the note. Fixed by appending
  `spend_ct` to the AAD, with `payload_authenticates_the_whole_envelope` as the
  regression test (it fails on the old code: `scan` returned the plaintext).
  No persisted envelope format exists yet, so the change has no compatibility
  cost.
- **F2 (stable, high): `redeem` could fail after mutating state.**
  The old loop applied each vault before evaluating the next one's fallible
  `mul_div`, so an overflow on a later vault returned `Err` with earlier vaults
  already debited and totals already moved. `redeem` is now plan-then-apply
  (`lib.rs:548-616`; plan `567-593`, apply `595-616`): every fallible
  computation happens before any mutation.
- **F3 (stable, high): `redeem` burned debt the collateral could not cover.**
  It redeemed the full vault debt and only capped the collateral payout, so a
  redeemer could burn 6 DRIP for collateral worth 1. Each vault now contributes
  at most what its collateral can pay for (`affordable`, `lib.rs:579-580`), and
  vaults that can cover nothing are skipped (`lib.rs:581-583`). A quotient that overflows `u128` saturates,
  since it can then afford any `u128` debt.

- **F4 (stable, design): The stability pool's collateral had no exit path.**
  Deposits were an aggregate with no per-depositor accounting, so liquidation
  gains could never be withdrawn by the depositors who absorbed the debt.
  Fixed with owner-keyed shares (`PoolShare { stable, collateral }`):
  `deposit_stability(owner, amount)`, `withdraw_stability(owner, amount)` and
  `claim_collateral(owner)`. A liquidation burns every stake pro-rata and
  credits its collateral by the same fraction; integer floors are handed out
  in deterministic `BTreeMap` order and the remainder goes to the last holder
  with a stake, so both sums are exact. `Pool` remains the aggregate and
  always equals the sum of the shares. Distribution is O(depositors) per
  liquidation: exact and auditable, which this engine values over gas.
- **F5 (stable, medium): Overflow paths mutated state before they could fail.**
  `deposit`, `mint` and `liquidate` updated a vault or the pool before a
  fallible `checked_add` on a total, so a failure left the bookkeeping broken
  (violating S1). Reachable with extreme-but-legal values across vaults. Every
  fallible computation now runs before the first mutation, with regression
  tests `deposit_overflow_leaves_state_unchanged`,
  `mint_overflow_leaves_state_unchanged` and
  `liquidation_overflow_leaves_state_unchanged`.

No finding remains open; the external review itself is the remaining step.

### Notes for the auditor (not fixed, by design or low severity)

- **N1: resolved, with one boundary.** `seal` now returns `SealError::Rng`
  instead of panicking when the OS RNG fails to fill the payload nonce. KEM
  encapsulation itself still panics if the OS RNG fails, because the
  RustCrypto API takes an infallible RNG (`UnwrapErr(SysRng)`,
  `crates/drypt-crypto/src/pq.rs:79`): the same behavior as the rest of the
  RustCrypto ecosystem, but an auditor should know where the boundary is.
- **N2: resolved.** `NotePlaintext` has a redacting `Debug` (no amount, `rho`
  or policy), covered by `debug_output_redacts_note_contents`, which now checks
  that no decimal or hex rendering of any field appears in the output and that
  all three fields are redacted.
- **N3: resolved by documentation.** `scan` returning `Ok(None)` cannot
  distinguish "not addressed to this view key" from "payload failed
  authentication": they are cryptographically indistinguishable to a view-only
  holder, and a recipient tag would publicly link every envelope sent to an
  address. The doc comment now says exactly that.
- **N4: resolved.** ML-DSA sign and verify now use the protocol context
  string `DSA_CONTEXT = b"drypt/mldsa/v0"`; the deterministic-signature KAT was
  deliberately updated.
- **N5: resolved.** `Params::max_price` (default `u128::MAX`, meaning no
  bound) is enforced by `check_price` on every price-taking call, so an
  operator can match the oracle's policy. Ratio overflow is still handled
  conservatively regardless: `None` always means the ratio is at least
  `u128::MAX`, never that a risky vault looks safe.
- **N6** A crash can leave a vault with debt and no collateral
  (liquidation remainder `lib.rs:509-517`, redemption apply `lib.rs:597-611`).
  The bad debt is not socialized or written off; it sits on the vault and in
  `total_debt`.
- **N7** `repay` caps at the vault's debt and returns what was repaid
  (`lib.rs:345-353`, cap at `350`); it does not move stable tokens: the
  caller/ledger does.
- **N8** Redemption skips a vault whose collateral cannot pay for even one wei
  of debt with non-zero collateral out; if every vault is like that the call
  is `NothingToRedeem`.
- **N9** Collateral in the pool is counted in `Pool.collateral` but is not
  part of `total_collateral` (it left the vaults), so S1 sums vaults only.
- **N10** `Envelope::open` does not authenticate the spend key: a
  wrong-but-well-formed 64-byte spend seed decapsulates by ML-KEM implicit
  rejection and returns keys, not an error. Callers must compare the derived
  owner tag with the note's owner before treating a note as theirs. Today only
  the CLI demo and the note crate's tests call it, so no wallet path relies on
  it yet. Covered by `view_only_holder_reads_the_amount_but_cannot_open_owner_keys`.

## Questions for the auditor

1. Is deterministic ML-DSA acceptable for this use, or is hedged signing
   required where a fault attacker is in the threat model?
2. Is the AEAD construction sound: a BLAKE3-derived key from the view KEM
   secret, ChaCha20-Poly1305, random 96-bit nonce per note, AAD = envelope?
   The nonce is fresh per encapsulation, but is a counter or derived nonce
   preferable?
3. Does the view/spend split leak the owner tag or nullifier key through
   timing, error paths or the KEM ciphertexts?
4. Are the rounding directions in the CDP safe in every path (mint, withdraw,
   liquidate, redeem), or can an adversary extract value by rounding?
5. Is `liquidate`'s cap (`max_repay`) correct under adversarial prices and dust
   vaults, and can the pool be griefed into paying more than the seized
   collateral is worth?
6. What is the right redemption policy for an insolvent vault: skip (current),
   cap and continue (current, for dust), or write the bad debt off?
7. Is the zeroization coverage (C7) complete for seeds, shared secrets and
   plaintext buffers?
8. Is the per-depositor distribution policy (integer floors in owner order,
   remainder to the last stake) acceptable, or should dust accrue to a pool
   buffer instead?

## How to reproduce

```sh
export CARGO_HOME=$PWD/.cargo-home   # vendored deps in this sandbox
cargo test -p drypt-crypto -p drypt-stable --offline
cargo clippy -p drypt-crypto -p drypt-stable --all-targets --offline --no-deps -- -D warnings
```

Pin the audited sources (run from the audited commit; the pin is authoritative
because a commit cannot contain its own hash):

```sh
shasum -a 256 Cargo.lock Cargo.toml crates/drypt-crypto/Cargo.toml \
  crates/drypt-crypto/src/*.rs crates/drypt-crypto/tests/*.rs \
  crates/drypt-stable/Cargo.toml crates/drypt-stable/src/*.rs \
  > docs/audit-snapshot.sha256
```

Both crates are `#![forbid(unsafe_code)]` (`drypt-crypto/src/lib.rs:12`,
`drypt-stable/src/lib.rs:12`).

## Proposed next audit: the portal and the desktop shell

_Added 2026-12-12. This section is a scope proposal for a **separate** review;
it is deliberately not covered by `docs/audit-snapshot.sha256`, which pins the
crypto and stable packages above and must not change under this heading._

The first audit reviews the cryptography; the keys are handled one layer up, in
the portal and the shell, so that layer needs its own brief.

In scope: `portal/src/**` (TypeScript) and `desktop/src-tauri/src/**` (Rust),
with `portal/tests/**` as the evidence of what is already pinned.

| Area | Files | What to audit |
| --- | --- | --- |
| Custody | `portal/src/custody.ts`, `portal/src/vault-gate.ts` | slot migration ordering, cipher round-trips, KDF parameter bounds, passphrase policy, reset paths |
| Note custody | `portal/src/notes.ts`, `portal/src/sealing.ts` | strict decoding, commitment verification, change handling |
| Transport | `portal/src/wire.ts`, `portal/src/rpc.ts`, `portal/src/desktop.ts` | request framing, timeouts, token handling, error surfaces |
| Session | `portal/src/session.ts`, `portal/src/lock.ts` | key lifetime, lock ordering against queued writes |
| Marks | `portal/src/mint-mark.ts`, `portal/src/qr.ts` | seal/open, size limits, encoder correctness |
| Shell | `desktop/src-tauri/src/vault.rs`, `.../main.rs`, `desktop/tauri.conf.json` | keychain use, command surface, CSP, window capabilities |
| Node serving | `crates/drypt-cli` HTTP surface | origin allowlist, bearer handling, CORS |

Assets, in order: the vault passphrase and the desktop master key; the sealed
notes (they are the funds); issuer seeds; the node bearer token; session keys.

Invariants to probe:

| ID | Invariant |
| --- | --- |
| P1 | No plaintext custody at rest: every slot is read and written through the encrypted document. |
| P2 | A legacy plaintext key is deleted only after the encrypted write carrying it succeeded. |
| P3 | Locking settles queued writes first and leaves no decrypted state in memory or the DOM. |
| P4 | Every stored or imported value is strictly decoded; a malformed note never becomes spendable or silently disappears. |
| P5 | Secrets never reach DOM text, logs or the clipboard without an explicit user action. |
| P6 | The wallet verifies a note's commitment on open; implicit KEM rejection is never treated as success. |
| P7 | The webview can only reach what it needs: CSP, loopback-only node, no dev origin in a release build. |
| P8 | KDF parameters are bounded and the passphrase floor is enforced at creation. |

Known gaps a reviewer should weigh: the wasm glue is compiled only for
`wasm32` and has no host tests; `rpc.ts`, `wasm.ts`, `desktop.ts`,
`node-status.ts` and `session.ts` have no tests; the node uses one shared
bearer token with no per-device authorization and no TLS of its own.

Reproduce the existing portal evidence:

```sh
cd portal && node --test tests/*.test.ts && npx tsc --noEmit
```
