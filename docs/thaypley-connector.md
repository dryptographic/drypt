# The thaypley connector

How an external account (thaypley, thay(cash), a passkey, a hardware wallet)
attests to a drypt profile without drypt ever storing that account. The ABI
lives in `crates/drypt-connectors`; this note is the integration contract for
the thaypley-side adapter.

## The flow

1. drypt picks a 32-byte nonce and an epoch, and computes
   `challenge = H(drypt/connector/challenge/v0, nonce || epoch_le)`.
2. The connector signs the challenge with the external account's key.
3. The connector returns a `Claim { connector, subject, epoch, signature }`.
4. drypt verifier for that connector checks the claim against the challenge.
5. drypt derives, locally:
   - `profile_key = H(drypt/connector/profile/v0, connector || subject || salt)`
   - `epoch_nullifier = H(drypt/connector/epoch/v0, connector || subject || epoch_le)`

## What each field means

| field | chosen by | meaning |
|---|---|---|
| `connector` | protocol | connector name, e.g. `thaypley`. A constant, never user input. |
| `subject` | connector | 32-byte commitment to the external account. drypt never sees the account. |
| `epoch` | drypt | attestation window; the challenge and the nullifier both bind it. |
| `signature` | connector | connector-specific bytes; opaque to drypt. |

## Properties drypt relies on

- **No user table.** The registry maps connector names to verifiers; nothing
  about a user is stored.
- **Unlinkable profiles.** `salt` is held by the user, so one external account
  can drive many drypt profiles that nobody can correlate.
- **One count per epoch.** Every client holding the same attestation derives
  the same `epoch_nullifier`; a second claim in the same epoch is a duplicate,
  without linking to any past or future epoch.
- **Replay bound.** The challenge includes the nonce and the epoch, so a
  signature cannot move to another session or another window.

## Writing the thaypley adapter

The adapter lives on the thaypley side, behind a feature flag, and does not
link drypt. It needs to:

1. Expose the account's public key commitment as `subject` (32 bytes).
2. Sign the challenge bytes with the account key, returning the connector's
   native signature encoding.
3. Never transmit the account identifier itself.

On the drypt side, implement `Verifier` for that signature scheme and register
it under the connector name:

    impl Verifier for ThaypleyVerifier {
        fn verify(&self, challenge: &Node, claim: &Claim) -> bool {
            // bind the subject to the key, then check the signature over challenge
        }
    }

    registry.register(thaypley, Box::new(ThaypleyVerifier::default()))?;

The ML-DSA connector in `crates/drypt-cli/src/main.rs` is the reference
implementation: it commits to the verifying key, checks the subject
commitment, and verifies the signature over the challenge.

## Security notes

- A verifier MUST check the signature over the exact challenge bytes; checking
  any other message defeats the epoch binding.
- A verifier MUST bind `subject` to the key that signed, otherwise a valid
  signature can be replayed with a different subject.
- Never derive `profile_key` server-side from a secret the user does not hold:
  the salt is what makes profiles unlinkable.

