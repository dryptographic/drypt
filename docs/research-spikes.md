# Research spikes

Four questions drypt must answer before it commits to a design. Each spike
states why it matters, what is actually known, the options on the table, and a
concrete exit criterion. Nothing here is a decision to ship: a spike closes when
drypt can make a decision with evidence, not before.

Status as of 2026-12-10: **all four spikes have evidence; spikes 1-3 have a
written decision and spike 4 has a measured prototype whose adoption is still
gated on an external audit.** Every source cited below was fetched from the
publisher this session unless the source list says otherwise. Numbers measured
on the drypt dev machine come from `drypt bench` or the `drypt-research` test
suite (macOS aarch64, release profile) and are indicative, not a spec: sizes are
exact, times are per-operation means.

## 1. PQ threshold signatures

**Question.** Can a t-of-n quorum hold one note-spend key (or validator key)
without any single device holding the whole secret, using post-quantum
primitives?

**Why drypt cares.** Custody is the product: notes, vault collateral and
eventually sequencer keys. A single ML-DSA-65 key on one machine is a single
point of theft. Threshold signing is also the building block for distributed
validators and for an ownerless AMM's upgrade authority.

**What is known.** ML-DSA-65 (already used in `drypt-crypto`) is a Fiat-Shamir
with aborts scheme; thresholdizing it is not standardized and is made awkward by
rejection sampling and per-party nonce handling. The field is active: a 2025
ACM survey covers threshold signatures across NIST standards and post-quantum
constructions (https://dl.acm.org/doi/10.1145/3772274), and there are recent
lattice threshold results, e.g. a compact lattice threshold signature
(https://eprint.iacr.org/2025/872) and lattice threshold blind signatures
(https://eprint.iacr.org/2025/1566).

**Options.**
- Threshold ML-DSA variant from the literature - closest to the existing key
  type, least mature proofs.
- Policy multisig (`n` independent ML-DSA signatures against a committed
  policy) - deployable now, no new cryptography, `n ×` the signature size.
- Hash-based multisig for custody (many one-time keys, conservative security) -
  large signatures, simple assumptions.
- MPC-in-the-head / garbled-circuit signing - strong assumptions, heavy
  interaction.

**Risks.** An unproven threshold scheme silently weakens custody; a bespoke
combination of papers is exactly what an external audit must not have to
reverse-engineer.

**Exit criterion.** A written comparison of at least two constructions with
their security assumptions, signature size, round count, and a recommendation
that explicitly separates "good enough for custody now" from "wait for
standardization".

**Evidence (2026-12-10).** The survey is Sedghighadikolaei and Yavuz,
_A Comprehensive Survey of Threshold Signatures: NIST Standards, Post-Quantum
Cryptography, Exotic Techniques, and Real-World Applications_
(arXiv:2311.05514; ACM Computing Surveys, https://dl.acm.org/doi/10.1145/3772274).
The compact lattice threshold signature is del Pino and Niot, _Finally! A
Compact Lattice-Based Threshold Signature_ (ePrint 2025/872, PKC 2025): for any
threshold `T` of at most 8 users the signature is close to one Dilithium
signature, it reduces to MLWE and SelfTargetMSIS, and it is essentially `T`
parallel Dilithium executions. Two more concrete schemes in the same archive:
TRaccoon (ePrint 2025/849) is a 3-round T-out-of-N threshold signature with
identifiable abort, and Olingo (ePrint 2025/1789) adds distributed key
generation and identifiable abort. Measured here as the baseline: an ML-DSA-65
signature is 3,309 B, a verifying key 1,952 B, verify 101 µs, sign 1.2 ms
(`drypt bench`).

| Construction | Assumptions | Signature | Rounds | Maturity |
| --- | --- | --- | --- | --- |
| Threshold Dilithium (2025/872) | MLWE + SelfTargetMSIS | ≈ one ML-DSA sig, `T ≤ 8` | Dilithium rounds, `T` parallel | 2025, proof, small committee only |
| TRaccoon / Olingo (2025/849, 2025/1789) | Module-LWE/SIS, Raccoon-style | Raccoon-size, masked shares | 3 | 2025, identifiable abort, DKG |
| Policy multisig (`n` independent ML-DSA signatures) | plain ML-DSA only | `n × 3,309 B` | 1 (offline) | deployable now, no new crypto |

**Decision.** For custody now, use a policy-level multisig: independent ML-DSA
keys with the spend policy committed in the note's `policy` field, verified by
the ledger. It is large (`n × 3,309 B`) but assumes nothing beyond the signature
scheme already shipped and needs no new cryptography to audit. Do not hold a
note key in a threshold scheme yet: `T ≤ 8` is a real limit (2025/872), and the
Raccoon-family schemes are months old. Re-evaluate threshold ML-DSA once a
construction is standardized or at least independently implemented.

## 2. PQ VRFs

**Question.** Is there a practical post-quantum verifiable random function for
leader selection and epoch randomness?

**Why drypt cares.** `drypt-consensus` elects a sequencer today by a single
producer; multi-producer selection needs unpredictable, verifiable randomness.
Connector epochs and any sampling in the AMM or stable engine would use it too.

**What is known.** The standard VRF interface and test vectors are RFC 9381
(https://www.rfc-editor.org/rfc/rfc9381.html): the document specifies
constructions "based on RSA and elliptic curves", so none of its suites is
post-quantum. The most concrete post-quantum candidate is LB-VRF (Esgin,
Kuchta, Sakzad, Steinfeld, Zhang, Sun, Chu, ePrint 2020/1222) from Module-SIS
and Module-LWE: an 84-byte VRF value, a proof of about 5 KB, about 3 ms to
evaluate and about 1 ms to verify. Its restriction is decisive for leader
election: it is a _few-time_ VRF, the number of outputs per key is bounded.

**Options.**
- Commit-reveal randomness beacon (hash chain + delayed reveal) - no VRF, but
  post-quantum with symmetric assumptions only.
- Lattice VRF from the literature - verifiable output, uncertain efficiency.
- Threshold randomness from a PQ signature scheme - depends on spike 1.

**Risks.** Biasability: a leader who can grind a reveal must not be able to
choose the epoch randomness. Any construction must bind the epoch and the
revealed value.

**Exit criterion.** Proof sizes and verify times for two candidate constructions
measured against a devnet block budget, or a documented decision to run
commit-reveal until a VRF is practical.

**Evidence (2026-12-10).** Commit-reveal is now implemented in
`crates/drypt-consensus/src/beacon.rs` (`Beacon`, `commitment`), with the epoch
bound into both the commitment and the output, contributions folded in peer
order so reveal order cannot matter, and a withheld reveal stalling the epoch
instead of quietly shrinking the contributor set. Measured with `drypt bench`:
a 128-peer round (128 commits, 128 reveals, finalize) costs 69.6 µs and yields a
32-byte output; the only assumption is BLAKE3.

| Construction | Assumptions | Proof | Verify | Limits |
| --- | --- | --- | --- | --- |
| Commit-reveal beacon (shipped) | BLAKE3 only | no proof, one reveal per peer | 69.6 µs per 128-peer round | needs a commit deadline; a withheld reveal stalls the epoch |
| LB-VRF (2020/1222) | Module-SIS + Module-LWE | ≈ 5 KB | ≈ 1 ms | few-time: bounded outputs per key |
| RFC 9381 suites | RSA or elliptic-curve DH | small | fast | **not post-quantum** |

**Decision.** Run commit-reveal for the devnet until a post-quantum VRF is
practical. LB-VRF is the one to watch, but a few-time VRF cannot key unbounded
epochs without rekeying, so it is not a drop-in for leader selection. The
caller must close the commit phase before accepting reveals; that timing is the
transport's job, not the beacon's.

## 3. Shielded staking

**Question.** What does it take for bonded stake to live in shielded notes while
validators still can be identified, rewarded, and slashed?

**Why drypt cares.** If consensus moves to validators, their bonds are the
system's security budget. Forcing those bonds to be public leaks the same
linkability drypt removes everywhere else; making them private must not make
slashing or double-sign detection impossible.

**What is known.** Proof-of-stake selects validators in proportion to holdings
(background: https://en.wikipedia.org/wiki/Proof_of_stake). drypt already has
nullifiers and per-epoch pseudonyms (`drypt-connectors::epoch_nullifier`), which
is the natural shape for a validator identity: one identity per epoch, no link
to past or future epochs. A shielded bond additionally needs a proof that the
committed amount is in range and that the note is unspent - drypt has an
append-only MMR and inclusion proofs but no general proof system yet.

**Options.**
- Stage 1: transparent bonding (public amount and key), private rewards.
- Stage 2: shielded bonds with a range proof and nullifier-based validator
  identity, once spike 4 gives drypt a proof system.
- Slashing design: reveal the bond only on proven misbehavior, or slash by
  nullifier without revealing the note.

**Risks.** Slashing privacy is adversarial asymmetry: an honest validator's
bond must not become linkable just because it was slashed. Unbonding and reward
accounting are where most designs leak.

**Exit criterion.** A written state machine for stake, unbond and slash, with an
explicit list of which fields are public, private, or revealed-on-misbehavior,
and a decision on whether stage 1 launches before any shielded version.

**State machine (2026-12-10).**

    Unbonded --bond--> Bonded --activate--> Active --unbond--> Unbonding
        ^                                                        |
        |                    (cooldown, still slashable)         |
        +---------------------- withdraw <-----------------------+
    Active/Unbonding --evidence--> Slashed --cooldown--> Unbonded (remainder)

Transitions and what each touches:

- **Bond.** Spend an ordinary note into a bond output whose policy commits the
  minimum amount and the unbonding delay. Public: the bond commitment (stage 1:
  the amount too), the epoch. Private: the amount (stage 2), the owner, the
  opening.
- **Activate.** The validator identity for epoch `e` is
  `epoch_nullifier(pseudonym_key, e)` - one identity per epoch, no link to past
  or future epochs, reusing the connector shape `drypt-connectors` already has.
  Public: the epoch identity and the epoch key. Private: the bond it derives
  from.
- **Unbond.** Public: the exit epoch. The bond stays slashable until
  `exit_epoch + cooldown`, so an exit cannot dodge a pending fault.
- **Slash.** Evidence is two conflicting signed votes from one epoch identity.
  Public: the evidence, the epoch identity, the slashed bond nullifier (so a
  bond cannot be slashed twice) and the slashed amount. Private: everything
  else about the owner.

Field visibility:

| Field | Public | Private | Revealed on misbehavior |
| --- | --- | --- | --- |
| Bond amount | stage 1 | stage 2 | the slashed fraction only |
| Owner / opening | | always | |
| Epoch identity | always | | |
| Bond nullifier | | always | on slash (double-slash guard) |
| Rewards | | always (per-epoch one-time address) | |
| Evidence | | | always |

**Decision.** Stage 1 ships first: transparent bonding (public amount and key)
with private rewards. Stage 2 (shielded bonds) waits for spike 4: the bond needs
a range proof that the committed amount clears the minimum, and slashing needs
the bond nullifier to be derivable from the epoch identity without revealing it
in the honest case. Both are proof-system statements. Rewards must go to
per-epoch one-time addresses from the first day, or reward claims re-link the
identities the epoch keys were built to separate.

## 4. Lattice SNARKs

**Question.** Which succinct proof system can drypt use for shielded transfers,
staking predicates, AMM correctness and vault solvency without giving up
post-quantum security?

**Why drypt cares.** Every privacy property beyond "hide the link" needs a
proof: amount conservation, range proofs, ownership predicates. Today the
ledger is commitment-based with nullifiers; a general proof system unlocks the
rest.

**What is known.** The PQ proof-system family splits into hash-based STARKs
(cheap verifier, large proofs), lattice-based arguments and folding schemes
(short-ish proofs, heavier verifiers), and MPC-in-the-head (conservative
assumptions, expensive prover). Lattice SNARK and folding constructions such as
LaBRADOR, LatticeFold and Greyhound are the obvious reading list. Their current
published numbers: a 2026 toolkit paper (ePrint 2026/1289) reports that
LaBRADOR-style schemes have fast provers and output sizes **under 100 KB for
arbitrarily large statements**; RoKoko (ePrint 2026/575) reports proofs of
**roughly 110 KB** with a linear-time prover and polylogarithmic verifier;
RoK and Roll (ePrint 2025/1220) were the first lattice SNARK to break the
quadratic proof-size barrier at `Õ(λ)`; Greyhound (ePrint 2024/1293) is the
lattice polynomial commitment underneath, with an `O(√N)` verifier that becomes
polylogarithmic when composed with LaBRADOR.

**Constraints from this repo.** The portal must verify proofs in a browser
(`portal/`), or the desktop shell must do it; `drypt-wasm` is the intended wasm
bridge but the wasm target is blocked in this sandbox. Proof size and verifier
time are therefore first-class, not an afterthought.

**Options.**
- Hash-based STARK-style proofs - PQ with symmetric assumptions, big proofs.
- Lattice folding/SNARK - smaller proofs, newer assumptions, heavier verifier.
- MPC-in-the-head - simplest assumptions, too slow for now.

**Risks.** A proof system on the consensus-critical path that later fails an
audit is a protocol rewrite. New constructions also carry the risk that the
security proof is for a variant nobody implements.

**Exit criterion.** A prototype circuit for one real statement (a range proof +
amount conservation on a shielded transfer), with measured proof size, prove
time, verify time, and a wasm feasibility note. Adoption requires an external
audit first.

**Evidence so far (2026-12-10).** Measured in this repo: BLAKE3 hashes a KiB in
1.5 µs (673 MiB/s); an MMR inclusion proof at 100,000 notes is 720 B in the
worst case and verifies in 4.4 µs; ML-DSA-65 verifies in 101 µs; a 128-peer
commit-reveal round costs 69.6 µs. For scale, a lattice argument's ~100 KB
proof is about three times a full devnet block payload (1,024 entries × 32 B =
32 KB) and about 140 MMR proofs - proof size, not verification, is the binding
constraint for a per-transfer proof. A hash-only range proof is not an
alternative: a Merkle path can prove membership of a committed value in a table,
but a hash commitment is not homomorphic, so it cannot link a hidden value
across a range check and an amount-conservation check without a proof system.
That is the technical reason this spike needs a real circuit.

**Prototype (2026-12-10).** `crates/drypt-research` implements the statement end
to end: a linear (Ajtai-style) commitment to amount bits, a STARK trace holding
the bits and a running accumulator, bit-ness and transition constraints
quotiented by the vanishing polynomials, and a FRI low-degree proof over BLAKE3
Merkle commitments. Parameters: 64-bit amounts, two inputs and two outputs,
trace 256 rows, evaluation domain 4,096. Release measurements
(`cargo test --release -p drypt-research -- --nocapture`): **proof 95,488 B
(93 KiB), prove 18.9 ms, verify 1.22 ms.** That is the exit criterion's
measurement for one real statement.

Limitations, stated plainly: there is no zero-knowledge masking, so the 16
queried trace rows are opened in the clear - the prototype measures cost, not
privacy. Parameters are fixed and the query count is 16. It is audited by
nobody.

The wasm note is reasoned, not measured: the code is pure Rust over BLAKE3 with
no OS calls, so it should build for `wasm32` unchanged, but the target cannot be
installed in this sandbox.

**Decision.** Feasible and affordable, not yet adoptable. A 93 KiB proof is
about three times a devnet block payload while 1.2 ms of verification is fine
for a browser, so proof size - not verifier time - is the constraint to attack
(batching, recursion, fewer bits per proof). Hash-based STARKs and lattice
arguments land in the same order of magnitude (~100 KB), so neither wins on
size alone. No proof system is adopted: adoption requires the external audit.

## Ordering and dependencies

- Spike 4 (proof system) unblocks the shielded half of spike 3.
- Spike 1 (threshold signatures) feeds consensus key management behind spike 2.
- None of these block the current devnet: the sequencer, portal and desktop
  shell run today on the existing primitives.

## Sources checked

Fetched from the publisher unless marked otherwise.

- Threshold signatures survey (Sedghighadikolaei, Yavuz): arXiv:2311.05514;
  ACM Computing Surveys https://dl.acm.org/doi/10.1145/3772274 _[DOI page
  returned 403; the arXiv abstract confirms the same title and authors]_
- Compact lattice threshold signature (del Pino, Niot): https://eprint.iacr.org/2025/872
- TRaccoon (identifiable abort): https://eprint.iacr.org/2025/849
- Olingo (threshold lattice signatures with DKG): https://eprint.iacr.org/2025/1789
- Lattice-based threshold blind signatures: https://eprint.iacr.org/2025/1566
- VRF interface and suites: https://www.rfc-editor.org/rfc/rfc9381.html
- LB-VRF, practical PQ few-time VRF: https://eprint.iacr.org/2020/1222
- Succinct lattice ZK toolkit: https://eprint.iacr.org/2026/1289
- RoKoko: https://eprint.iacr.org/2026/575
- RoK and Roll: https://eprint.iacr.org/2025/1220
- Greyhound polynomial commitments: https://eprint.iacr.org/2024/1293
- Proof of stake (background, not re-checked this session): https://en.wikipedia.org/wiki/Proof_of_stake
- VRF (background, not re-checked this session): https://en.wikipedia.org/wiki/Verifiable_random_function
