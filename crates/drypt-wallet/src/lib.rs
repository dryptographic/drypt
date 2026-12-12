//! drypt-wallet: the client side of a drypt note.
//!
//! A wallet expands a recovery phrase into the two KEM seeds an address needs,
//! opens sealed notes addressed to it, and derives the nullifier that spends
//! them. The node never sees any of this: it indexes commitments, and only the
//! wallet can link one to itself.
//!
//! Secrets stay in this crate: seeds are zeroized on drop and [`Wallet`]'s
//! `Debug` output never contains key material.

#![forbid(unsafe_code)]

use drypt_crypto::{
    Blake3Hasher, MlKem768Kem, NotePlaintext, OpenError, SealError, SealedNote, dsa_sign,
    dsa_verifying_key, hash_parts, kem_keypair, open, scan, seal,
};
use drypt_note::{Address, KemError, Node, Note, NoteKeys};
use zeroize::Zeroizing;

/// Domain for phrase expansion.
///
/// A phrase must mean the same thing in every drypt wallet and nothing else, so
/// the domain is wallet-scoped rather than reused from a demo binary.
pub const DOMAIN_SEED: &[u8] = b"drypt/wallet/seed/v0";

/// A wallet: the two KEM seeds behind one address.
pub struct Wallet {
    view_seed: Zeroizing<[u8; 64]>,
    spend_seed: Zeroizing<[u8; 64]>,
}

impl Wallet {
    /// Expands a recovery phrase into the view and spend seeds.
    ///
    /// The same phrase always yields the same address; different phrases are
    /// independent because each seed is domain-separated BLAKE3 output.
    pub fn from_phrase(phrase: &str) -> Self {
        Self {
            view_seed: Zeroizing::new(expand(phrase, b"view")),
            spend_seed: Zeroizing::new(expand(phrase, b"spend")),
        }
    }

    /// The public address to hand out. Secrets are not included.
    pub fn address(&self) -> Address {
        let view = kem_keypair(&self.view_seed);
        let spend = kem_keypair(&self.spend_seed);
        Address {
            view_pk: view.public_key,
            spend_pk: spend.public_key,
        }
    }

    /// Opens a sealed note addressed to this wallet: amount, `rho`, asset and
    /// the one-time keys. Fails when the note is not addressed here.
    pub fn open(&self, sealed: &SealedNote) -> Result<(NotePlaintext, NoteKeys), OpenError> {
        open(
            sealed,
            &MlKem768Kem,
            &Blake3Hasher,
            &self.view_seed[..],
            &self.spend_seed[..],
        )
    }

    /// View-only read: the amount, without the ability to spend.
    pub fn scan(&self, sealed: &SealedNote) -> Result<Option<NotePlaintext>, KemError> {
        scan(sealed, &MlKem768Kem, &self.view_seed[..])
    }

    /// Seals an output note to `recipient`, returning the wire form and the
    /// note whose commitment the ledger will hold.
    pub fn seal_output(
        &self,
        recipient: &Address,
        counter: u64,
        plaintext: &NotePlaintext,
    ) -> Result<(SealedNote, Note), SealError> {
        let (sealed, keys) = seal(&MlKem768Kem, &Blake3Hasher, recipient, counter, plaintext)?;
        Ok((sealed, plaintext.to_note(&keys, &Blake3Hasher)))
    }

    /// Signs a @handle claim for this wallet's address.
    ///
    /// The signing key is derived from the spend seed, so one recovery phrase
    /// is one handle identity and the node can verify a claim without ever
    /// seeing the phrase. Returns `(verifying_key, signature)`.
    pub fn sign_handle(&self, message: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let seed = hash_parts(b"drypt/wallet/handle/v0", &[&self.spend_seed[..]]);
        (dsa_verifying_key(&seed), dsa_sign(&seed, message))
    }

    /// Opens a sealed note and derives what spending it reveals: the note's
    /// commitment and its nullifier.
    pub fn spend(&self, sealed: &SealedNote) -> Result<Spend, OpenError> {
        let (plaintext, keys) = self.open(sealed)?;
        Ok(spend_of(&plaintext, &keys))
    }
}

impl core::fmt::Debug for Wallet {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Wallet")
            .field("view", &"<redacted>")
            .field("spend", &"<redacted>")
            .finish()
    }
}

/// What a wallet learns when it opens one of its notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spend {
    /// The public note.
    pub note: Note,
    /// Its leaf in the ledger's note tree.
    pub commitment: Node,
    /// The tag revealed when it is spent.
    pub nullifier: Node,
}

impl Spend {
    /// Does this spend belong to the note at `commitment`?
    pub fn is_for(&self, commitment: &Node) -> bool {
        self.commitment == *commitment
    }
}

/// Derives a spend from an opened plaintext and its keys.
pub fn spend_of(plaintext: &NotePlaintext, keys: &NoteKeys) -> Spend {
    let note = plaintext.to_note(keys, &Blake3Hasher);
    Spend {
        commitment: note.commitment(&Blake3Hasher),
        nullifier: note.nullifier(&keys.nullifier_key, &Blake3Hasher),
        note,
    }
}

/// Domain-separated expansion of a phrase into one 64-byte seed.
fn expand(phrase: &str, label: &[u8]) -> [u8; 64] {
    let mut out = [0u8; 64];
    let mut filled = 0;
    let mut counter = 0u32;
    while filled < out.len() {
        let chunk = hash_parts(
            DOMAIN_SEED,
            &[phrase.as_bytes(), label, &counter.to_le_bytes()],
        );
        let take = (out.len() - filled).min(chunk.len());
        out[filled..filled + take].copy_from_slice(&chunk[..take]);
        filled += take;
        counter += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plaintext(amount: u64) -> NotePlaintext {
        NotePlaintext {
            amount,
            rho: [4u8; 32],
            asset: [0u8; 32],
        }
    }

    #[test]
    fn a_phrase_always_yields_the_same_address() {
        let a = Wallet::from_phrase("correct horse battery staple");
        let b = Wallet::from_phrase("correct horse battery staple");
        assert_eq!(a.address(), b.address());

        let other = Wallet::from_phrase("correct horse battery stapler");
        assert_ne!(a.address(), other.address());

        // The view and spend halves are independent keys, not a shared one.
        let address = a.address();
        assert_ne!(address.view_pk, address.spend_pk);
    }

    #[test]
    fn a_sealed_note_opens_only_where_it_was_sent() {
        let sender = Wallet::from_phrase("sender");
        let recipient = Wallet::from_phrase("recipient");
        let stranger = Wallet::from_phrase("stranger");

        let (sealed, output) = sender
            .seal_output(&recipient.address(), 7, &plaintext(1_000))
            .expect("seal");

        let spend = recipient.spend(&sealed).expect("open");
        assert_eq!(spend.commitment, output.commitment(&Blake3Hasher));
        assert_eq!(spend.note.amount, 1_000);
        assert_eq!(spend.note.rho, [4u8; 32]);

        // A different wallet cannot open it: the payload authenticates under
        // the recipient's view key only.
        assert!(stranger.open(&sealed).is_err());
        assert_eq!(stranger.scan(&sealed).expect("scan"), None);

        // The view key alone reads the amount but cannot spend.
        assert_eq!(
            recipient.scan(&sealed).expect("scan"),
            Some(plaintext(1_000))
        );
    }

    #[test]
    fn the_nullifier_is_the_one_the_protocol_defines() {
        let wallet = Wallet::from_phrase("nullifier");
        let (sealed, _) = wallet
            .seal_output(&wallet.address(), 1, &plaintext(42))
            .expect("seal");
        let spend = wallet.spend(&sealed).expect("open");
        let (plaintext, keys) = wallet.open(&sealed).expect("open");
        let expected = plaintext.to_note(&keys, &Blake3Hasher);
        assert_eq!(spend.commitment, expected.commitment(&Blake3Hasher));
        assert_eq!(
            spend.nullifier,
            expected.nullifier(&keys.nullifier_key, &Blake3Hasher)
        );
        assert!(spend.is_for(&spend.commitment));
        assert!(!spend.is_for(&[0u8; 32]));
    }

    #[test]
    fn debug_output_never_contains_key_material() {
        let wallet = Wallet::from_phrase("debug");
        let rendered = format!("{wallet:?}");
        assert!(rendered.contains("<redacted>"), "{rendered}");
        assert!(!rendered.contains("debug"), "{rendered}");
    }
}
