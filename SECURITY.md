# Security policy

## Status

drypt is an **unaudited devnet**. Version `0.0.x` is not safe for real funds.
Do not deploy it where a bug could move money.

## Reporting a vulnerability

Use GitHub's private vulnerability reporting on the repository
("Security" tab -> "Report a vulnerability"). If that is unavailable, contact
a maintainer privately; do not open a public issue for a security bug.

Please include: the affected component and version, a minimal reproduction,
and the impact you believe it has.

## What to expect

- Acknowledgement within 72 hours.
- An assessment and a remediation plan within 14 days.
- A coordinated disclosure: we aim to publish within 90 days of the report,
  earlier once a fix ships. Credit is given unless you ask otherwise.
- There is no bug bounty. We will not promise money we do not have.

## Scope

In scope: `crates/`, `portal/`, `desktop/`, and the build scripts. The
auditable invariants and the current audit scope are in `docs/audit-scope.md`
and `docs/dryptographic-manifest.md`.

Out of scope: the devnet sequencer being a single machine (a known,
documented limitation), and anything in `crates/drypt-research` - it is a
prototype and is not wired into the protocol.

## Cryptography

The primitives are ML-KEM-768, ML-DSA-65, BLAKE3, and ChaCha20-Poly1305
(`docs/adr/0001-primitives.md`). Reports that a primitive is broken are in
scope; reports that a classical primitive should be used instead are not,
for reasons the manifest states.
