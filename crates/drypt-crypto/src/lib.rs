//! drypt-crypto: the post-quantum primitives behind drypt.
//!
//! - [`hash`]: BLAKE3 with strict domain separation, implementing both the
//!   ledger's [`drypt_ledger::NodeHasher`] and the note protocol's
//!   [`drypt_note::NoteHasher`].
//! - [`pq`]: ML-KEM-768 (FIPS 203) and ML-DSA-65 (FIPS 204).
//! - [`seal`]: note envelopes and authenticated payloads.
//!
//! No primitive here is invented. Every algorithm is standardized and comes
//! from the RustCrypto implementations; this crate only wires them together.

#![forbid(unsafe_code)]

pub mod hash;
pub mod pq;
pub mod seal;

pub use hash::{Blake3Hasher, hash_parts};
pub use pq::{
    DSA_CONTEXT, DSA_SEED_LEN, DSA_SIGNATURE_LEN, DSA_VERIFYING_KEY_LEN, KEM_CIPHERTEXT_LEN,
    KEM_PUBLIC_KEY_LEN, KEM_SEED_LEN, KemKeypair, MlKem768Kem, dsa_sign, dsa_verify,
    dsa_verifying_key, kem_keypair,
};
pub use seal::{NotePlaintext, OpenError, SealError, SealedNote, open, scan, seal};

/// A 32-byte hash output, shared with the ledger and note crates.
pub type Node = drypt_ledger::Node;

#[cfg(test)]
mod tests {
    use super::*;
    use drypt_ledger::{Ledger, verify};

    #[test]
    fn ledger_runs_on_blake3() {
        let mut ledger = Ledger::new(Blake3Hasher);
        let commitment = [1u8; 32];
        let block = ledger
            .draft(vec![commitment], vec![[2u8; 32]], Vec::new(), Vec::new())
            .expect("draft");
        ledger.apply(&block).expect("apply");

        let proof = ledger.prove_note(0).expect("proof");
        assert!(verify(
            &Blake3Hasher,
            ledger.notes_root(),
            &commitment,
            &proof
        ));
        assert!(ledger.is_spent(&[2u8; 32]));
        assert!(!verify(
            &Blake3Hasher,
            ledger.notes_root(),
            &[9u8; 32],
            &proof
        ));
    }
}
