# ADR 0005: The USD rail

- Status: decided (2026-12-17): USD is a unit of account only; any
  registered asset can back a vault at the quorum price in force; no
  imported fiat. See ADR 0017 for the record.
- Gate: G4 in `docs/dryptographi-manifest.md`

## Context

There is no USD in drypt. The stable unit is a USD-denominated credit
engine that takes its price from the caller (`crates/drypt-stable/src/lib.rs`);
the AMM is unbacked pool accounting; fiat ramps and bridges are v1 non-goals
(`docs/product-spec.md`). Nothing in the tree references Base, EVM, or USDC
as an implementation.

A fiat ramp inside drypt would make drypt a money transmitter and require a
user table, which contradicts the no-user-table property
(`docs/thaypley-connector.md`).

## Decision

Proposed, in stages:

1. **Now: no USD.** Finish G0 and the audit first. A USD rail before
   conservation is a liability, not a feature.
2. **USDC as an imported asset.** Add a bridge/attestation verifier through
   the connector ABI (`docs/thaypley-connector.md`) and register USDC as an
   issued asset whose issuer is the bridge. Disclose the imported trust
   (Circle's freeze capability, bridge custody) instead of hiding it.
3. **A partner on-ramp.** A regulated processor delivers USDC to the user's
   own address. drypt attests to the address, never the identity; drypt stays
   out of KYC.
4. **DRIP as native credit.** The stable unit keeps its USD denomination with
   a real oracle, alongside the imported USDC asset.

## Consequences

- USD becomes an ordinary registry asset, so the existing note, mint and
  issuer paths apply (`crates/drypt-asset/src/lib.rs`).
- The oracle is an external dependency with its own failure modes; the stable
  engine's refusal to trust a price source stays documented.
- Bridge risk is explicit and named. A post-quantum signature on an
  attestation does not make the attested chain's custody trustworthy.

## Alternatives considered

- **A native fiat ramp.** Rejected: regulatory burden and a user table.
- **A Base/EVM bridge.** Rejected: it imports an EVM execution surface and
  classical cryptography, and drypt is sovereign by design.
- **No USD at all.** Honest, but it leaves the stable unit without a
  redemption path; the staged import is the smaller step.
