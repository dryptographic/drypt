# The dryptographi manifest

Version 0.1 · 2026-12-12 · the constitution drypt is judged against

Where an article describes the present, it is true today and carries evidence.
Where it describes an obligation, it says so. Nothing here is marketing.

## Article 1 · The name

dryptographi is the discipline. dryptocurrency is the money. d is the mark.
drypt is the system. One thing, three names. (`docs/product-spec.md`)

## Article 2 · The note is the atom

Value lives in notes, not accounts. A note is a commitment to
`(amount, owner, rho, asset)`, sealed so only its owner can open it
(`crates/drypt-note/src/lib.rs`).

The ledger sees commitments and nullifiers, never notes. The node is untrusted
for privacy: it may answer wrongly, but it cannot open a note or derive an
owner (`docs/product-spec.md`).

There is no user table. Connectors attest to an account without drypt ever
storing it (`docs/thaypley-connector.md`).

## Article 3 · Sovereignty

drypt is not a rollup of anyone. There is no chain above it. No Base.
Sovereignty is not a slogan: it means drypt owns its consensus, its bridges
and its failures. We accept that cost.

Local-first: a full node runs on modest hardware, and the desktop shell is a
first-class node (`README.md`).

## Article 4 · Post-quantum honesty

The primitives today are ML-KEM-768, ML-DSA-65, BLAKE3 and ChaCha20-Poly1305
(`Cargo.toml`, `docs/adr/0001-primitives.md`).

SLH-DSA and Falcon are not in the tree. We do not claim them.

No "quantum-safe" marketing. Every claim names its assumption: MLWE/SIS for the
lattice primitives, hash security for BLAKE3, and the proof system's
assumptions once chosen.

Hybrid mode wherever a classical primitive remains, especially transport and
bridges.

Key size is a budget, not a detail: an ML-DSA-65 signature is 3,309 B and a
verifying key 1,952 B (`docs/adr/0001-primitives.md`). We design for that cost.

## Article 5 · Custody

Self-custody. A phrase derives the keys; they never leave the device
(`docs/product-spec.md`).

Secrets are zeroized; `Debug` is redacted.

The vault gate is the front door, and auto-lock is a feature, not friction.

## Article 6 · Money

The native unit is drypt. The registry holds fungible assets. Issuance is
issuer-gated by ML-DSA (`docs/product-spec.md`).

The stable unit is USD-denominated credit, not USD
(`crates/drypt-stable/src/lib.rs`).

The AMM is ownerless and pools are pair-addressed.

A mint is an authorisation bound to a note in the same block, so authority
cannot be separated from what it minted.

## Article 7 · Proof before money

A commitment without a range proof and a conservation proof is a promise,
not money.

Today the ledger inserts nullifiers without proving ownership or value
(`crates/drypt-ledger/src/lib.rs`). This is the first obligation.

The proof must be post-quantum-plausible: hash-based transparency over
pairings.

Until it lands, drypt is a devnet and says so (`README.md`).

## Article 8 · Consensus

Today there is one devnet sequencer (`crates/drypt-consensus/src/lib.rs`).

The direction is proof of stake, post-quantum, with note-backed stake.

We do not call a single producer a network, and we do not call stake
"proof of stake" before stake exists.

Randomness must be verifiable, unpredictable and post-quantum. Until it is,
a fixed validator set is the honest choice.

## Article 9 · Audit and reproducibility

Every release is reproducible (`scripts/repro-check.sh`, `AGENT.md`).

The audit pin is content-addressed, not commit-addressed
(`docs/audit-scope.md`, `docs/audit-snapshot.sha256`).

No launch before an external audit of the whole money path, not only the
crypto and stable crates (`docs/audit-scope.md`).

Findings are public. The invariants are the constitution
(`docs/audit-scope.md`).

## Article 10 · Interfaces

Keyboard-first. Zero radius. Hairline borders. Monospaced numerals. Dense
tables. One accent. No shadows as decoration (`docs/product-spec.md`).

Every pixel that is not information is removed.

TUI, GUI and CLI are peers over one wire contract.

No telemetry. No accounts. No dark patterns.

## Article 11 · Ownership

drypt is owned by no one and contributed to by many
(`LICENSE`: "the drypt contributors").

MIT. The name and the droplet mark are held in trust by the drypt
organisation, not by a company.

thaypley is a connector, not a parent
(`crates/drypt-connectors/src/thaypley.rs`).

Governance is public, and no single maintainer can change an invariant alone.

## Article 12 · Anti-manifest

No EVM cosplay.

No token sale.

No KYC inside drypt.

No "quantum-safe" claim without a named assumption.

No feature that cannot be explained in one sentence a cryptographer accepts.

No decoration that implies data.

## Article 13 · Precipitation

The mark is a droplet because the system is a cycle.

- **Vapour**: a note is sealed before it enters the ledger.
- **Precipitation**: issuance and the faucet.
- **Subterranean waterways**: the commitment MMR and nullifier set move
  value unseen.
- **Aquifer**: pools and vaults hold reserves.
- **Spring**: spend and redemption return value to the surface.

This is identity language, not architecture. The architecture is Articles 2-9.

## Article 14 · Invariants

Holding today: C1-C8 for crypto, S1-S8 for the stable engine
(`docs/audit-scope.md`).

Missing and named:

- **I1 spend authorisation**: a nullifier must prove it belongs to a note.
- **I2 value conservation and range**: outputs equal inputs, within range.
- **I3 non-inclusion**: a light client must be able to verify unspentness.

The nullifier set is linear today (`crates/drypt-ledger/src/lib.rs`).

The commons invariants, each with its status as of the record
(`docs/adr/0015-the-commons-invariants.md`):

- **O0 no single act defines the chain**: not holding; genesis is a ceremony
  the code does not yet enforce.
- **O1 no single key mints**: partly; issuance is a policy quorum with a cap
  and a per-mint limit, and the portal's default flow is still one key.
- **O2 only the rule moves a pool**: holding by rule; ownerless by proof
  waits on G0.
- **O3 no single validator finalizes**: partly; the set is committed and
  certificates are bound to it, but attestation keys are configured rather
  than resolved from chain state, and slashing needs stake.
- **O4 no single price source**: partly; a feeder quorum is enforced when
  configured, and the raw path remains otherwise.
- **O5 no single party changes a rule**: partly; the governance record exists
  and is tested, and is not yet chain state or an engine input.

## Article 15 · Gates

- **G0** proofs (I1-I3).
- **G1** authenticated consensus.
- **G2** external audit of the money path.
- **G3** multi-node testnet.
- **G4** USD as an imported asset, never as a promise.
- **G5** launch.
