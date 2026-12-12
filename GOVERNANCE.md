# Governance

drypt is owned by no one and contributed to by many. The copyright is held by
"the drypt contributors" (`LICENSE`); the name and the droplet mark are held
in trust for the project (see `TRADEMARK.md`). There is no company, no token,
and no controlling shareholder.

## Principles

1. The constitution is `docs/dryptographic-manifest.md`. Decisions are
   measured against it, not against a roadmap.
2. Invariants change slowly and publicly. Anything in the manifest's
   Article 14, or an audited invariant in `docs/audit-scope.md`, needs a
   public RFC and a maintainer quorum - never one person.
3. Code is sovereign: no hosted service is required to use drypt, and no
   telemetry is accepted.
4. Consensus is rough but real: lazy consensus on routine changes, an
   explicit vote when someone objects.

## Maintainers

Maintainers are contributors with merge rights, listed in `MAINTAINERS.md`
once one exists. The rules:

- One maintainer may merge routine changes after review.
- Two maintainers must approve changes to a cryptographic primitive, an
  invariant, a wire format, or the audit scope.
- A maintainer who has not participated for 12 months becomes emeritus, not
  removed from history.
- Anyone can become a maintainer by sustained, reviewed contribution; a
  quorum of existing maintainers decides.

## RFCs and ADRs

- **RFC**: a proposal that changes consensus, cryptography, invariants, or
  governance. Open it as a document under `docs/rfc/`, leave it open for at
  least 14 days, and record objections in the thread.
- **ADR**: the decision record that survives an RFC (`docs/adr/`). ADRs are
  immutable once accepted; a later ADR supersedes an earlier one.

## Releases

- Versions follow semver while the project is `0.0.x`.
- Every release is reproducible (`scripts/repro-check.sh`) and carries the
  audit pin it was built from (`docs/audit-snapshot.sha256`).
- No release is tagged "stable" or "production" before an external audit of
  the money path (gate G2 in the manifest).

## Code of conduct

Participation is governed by `CODE_OF_CONDUCT.md`. Conduct reports go to the
maintainers; a maintainer who is the subject of a report is excluded from
handling it.
