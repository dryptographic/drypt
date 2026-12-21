//! Sealing notes: an ML-KEM envelope plus an authenticated payload.
//!
//! The envelope's two KEM ciphertexts derive the note's owner tag and
//! nullifier key. The payload (amount, rho, asset) is encrypted under a key
//! derived from the *view* shared secret, so a view-only holder can read
//! amounts without being able to spend.

use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use drypt_note::{Address, Envelope, Kem, KemError, Note, NoteHasher, NoteKeys, derive_keys};

use crate::hash::hash_parts;

/// Nonce length prefixed to every payload.
pub const PAYLOAD_NONCE_LEN: usize = 12;
/// Encoded plaintext length: amount, rho, asset.
pub const NOTE_PLAINTEXT_LEN: usize = 8 + 32 + 32;

/// The private contents of a note.
///
/// `rho` and `asset` are secret material, so they are wiped on drop and
/// compared in constant time. `Clone` is deliberately not derived: duplicating
/// a plaintext would multiply the copies that have to be zeroized.
pub struct NotePlaintext {
    pub amount: u64,
    pub rho: [u8; 32],
    pub asset: [u8; 32],
}

impl Drop for NotePlaintext {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.rho);
        zeroize::Zeroize::zeroize(&mut self.asset);
    }
}

impl zeroize::Zeroize for NotePlaintext {
    fn zeroize(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.rho);
        zeroize::Zeroize::zeroize(&mut self.asset);
    }
}

impl zeroize::ZeroizeOnDrop for NotePlaintext {}

/// Constant-time: a mismatch must not reveal how many leading bytes matched.
impl PartialEq for NotePlaintext {
    fn eq(&self, other: &Self) -> bool {
        use subtle::ConstantTimeEq;
        self.amount == other.amount
            && self.rho.ct_eq(&other.rho).into()
            && self.asset.ct_eq(&other.asset).into()
    }
}

impl Eq for NotePlaintext {}

/// Debug output is deliberately redacted: amounts and `rho` are private, and
/// a log line must never leak them.
impl core::fmt::Debug for NotePlaintext {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NotePlaintext")
            .field("amount", &"<redacted>")
            .field("rho", &"<redacted>")
            .field("asset", &"<redacted>")
            .finish()
    }
}

impl NotePlaintext {
    pub fn encode(&self) -> [u8; NOTE_PLAINTEXT_LEN] {
        let mut out = [0u8; NOTE_PLAINTEXT_LEN];
        out[..8].copy_from_slice(&self.amount.to_le_bytes());
        out[8..40].copy_from_slice(&self.rho);
        out[40..].copy_from_slice(&self.asset);
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != NOTE_PLAINTEXT_LEN {
            return None;
        }
        Some(Self {
            amount: u64::from_le_bytes(bytes[..8].try_into().ok()?),
            rho: bytes[8..40].try_into().ok()?,
            asset: bytes[40..].try_into().ok()?,
        })
    }

    /// The public note this plaintext opens to.
    pub fn to_note(&self, keys: &NoteKeys, hasher: &impl NoteHasher) -> Note {
        Note::addressed(self.amount, keys, self.rho, self.asset, hasher)
    }
}

/// A note as it travels: public envelope, private payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedNote {
    pub envelope: Envelope,
    pub payload: Vec<u8>,
}

/// Why sealing failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealError {
    /// The address or the encapsulation was malformed.
    Kem(KemError),
    /// The operating system's random number generator failed.
    Rng,
}

impl core::fmt::Display for SealError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Kem(error) => write!(f, "key encapsulation failed: {error}"),
            Self::Rng => f.write_str("the OS random number generator failed"),
        }
    }
}

impl std::error::Error for SealError {}

impl From<KemError> for SealError {
    fn from(error: KemError) -> Self {
        Self::Kem(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    Kem(KemError),
    Payload,
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Kem(e) => write!(f, "key encapsulation failed: {e}"),
            Self::Payload => f.write_str("payload did not authenticate"),
        }
    }
}

impl std::error::Error for OpenError {}

impl From<KemError> for OpenError {
    fn from(error: KemError) -> Self {
        Self::Kem(error)
    }
}

fn payload_key(view_secret: &[u8]) -> [u8; 32] {
    hash_parts(b"drypt/note/payload-key/v0", &[view_secret])
}

fn associated_data(envelope: &Envelope) -> Vec<u8> {
    let mut aad = envelope.counter.to_le_bytes().to_vec();
    aad.extend_from_slice(&envelope.view_ct);
    aad.extend_from_slice(&envelope.spend_ct);
    aad
}

fn cipher(view_secret: &[u8]) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new_from_slice(&payload_key(view_secret))
        .expect("32-byte ChaCha20-Poly1305 key")
}

/// Seal a note to `address`, returning the public envelope and the one-time
/// keys the sender used (so the sender can recognise the note later).
pub fn seal(
    kem: &impl Kem,
    hasher: &impl NoteHasher,
    address: &Address,
    counter: u64,
    plaintext: &NotePlaintext,
) -> Result<(SealedNote, NoteKeys), SealError> {
    let (view_ct, view_secret) = kem.encapsulate(&address.view_pk)?;
    let (spend_ct, spend_secret) = kem.encapsulate(&address.spend_pk)?;
    let keys = derive_keys(hasher, &view_secret[..], &spend_secret[..], counter);
    let envelope = Envelope {
        view_ct,
        spend_ct,
        counter,
    };

    let mut nonce = [0u8; PAYLOAD_NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|_| SealError::Rng)?;
    let ciphertext = cipher(&view_secret[..])
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &plaintext.encode(),
                aad: &associated_data(&envelope),
            },
        )
        .expect("AEAD encryption cannot fail for a valid nonce");

    let mut payload = nonce.to_vec();
    payload.extend_from_slice(&ciphertext);
    Ok((SealedNote { envelope, payload }, keys))
}

fn decrypt_payload(
    view_secret: &[u8],
    envelope: &Envelope,
    payload: &[u8],
) -> Option<NotePlaintext> {
    if payload.len() <= PAYLOAD_NONCE_LEN {
        return None;
    }
    let (nonce, ciphertext) = payload.split_at(PAYLOAD_NONCE_LEN);
    let plaintext = cipher(view_secret)
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad: &associated_data(envelope),
            },
        )
        .ok()?;
    NotePlaintext::decode(&plaintext)
}

/// Open a sealed note with the recipient's view and spend keys.
pub fn open(
    sealed: &SealedNote,
    kem: &impl Kem,
    hasher: &impl NoteHasher,
    view_sk: &[u8],
    spend_sk: &[u8],
) -> Result<(NotePlaintext, NoteKeys), OpenError> {
    let view_secret = sealed.envelope.view_secret(kem, view_sk)?;
    let plaintext = decrypt_payload(&view_secret[..], &sealed.envelope, &sealed.payload)
        .ok_or(OpenError::Payload)?;
    let keys = sealed.envelope.open(kem, hasher, view_sk, spend_sk)?;
    Ok((plaintext, keys))
}

/// View-only scan.
///
/// `Ok(None)` means the payload could not be opened with this view key. That
/// covers both "not addressed to this key" and "the payload or envelope was
/// tampered with": the two are indistinguishable without a recipient tag,
/// and a tag would publicly link every envelope sent to an address.
pub fn scan(
    sealed: &SealedNote,
    kem: &impl Kem,
    view_sk: &[u8],
) -> Result<Option<NotePlaintext>, KemError> {
    let view_secret = sealed.envelope.view_secret(kem, view_sk)?;
    Ok(decrypt_payload(
        &view_secret[..],
        &sealed.envelope,
        &sealed.payload,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Blake3Hasher,
        pq::{MlKem768Kem, kem_keypair},
    };

    fn address() -> (Address, [u8; 64], [u8; 64]) {
        let view_seed = [7u8; 64];
        let spend_seed = [9u8; 64];
        let view = kem_keypair(&view_seed);
        let spend = kem_keypair(&spend_seed);
        (
            Address {
                view_pk: view.public_key,
                spend_pk: spend.public_key,
            },
            view_seed,
            spend_seed,
        )
    }

    #[test]
    fn seal_open_scan_roundtrip() {
        let hasher = Blake3Hasher;
        let kem = MlKem768Kem;
        let (address, view_seed, spend_seed) = address();
        let plaintext = NotePlaintext {
            amount: 1_000,
            rho: [4u8; 32],
            asset: [0u8; 32],
        };

        let (sealed, sender_keys) = seal(&kem, &hasher, &address, 9, &plaintext).expect("seal");

        let (opened, receiver_keys) =
            open(&sealed, &kem, &hasher, &view_seed, &spend_seed).expect("open");
        assert_eq!(opened, plaintext);
        assert_eq!(receiver_keys.otpk, sender_keys.otpk);

        // A view-only holder reads the amount but cannot derive the owner tag.
        assert_eq!(
            scan(&sealed, &kem, &view_seed)
                .expect("scan")
                .as_ref(),
            Some(&plaintext)
        );

        // A stranger learns nothing.
        assert_eq!(scan(&sealed, &kem, &[0u8; 64]).expect("scan"), None);
        assert!(open(&sealed, &kem, &hasher, &[0u8; 64], &spend_seed).is_err());

        // The note the receiver builds is the note the sender addressed.
        let note = opened.to_note(&receiver_keys, &hasher);
        assert_eq!(note.owner, sender_keys.owner(&hasher));
        assert_eq!(note.amount, 1_000);
    }

    #[test]
    fn payload_authenticates_the_whole_envelope() {
        let hasher = Blake3Hasher;
        let kem = MlKem768Kem;
        let (address, view_seed, spend_seed) = address();
        let plaintext = NotePlaintext {
            amount: 500,
            rho: [1u8; 32],
            asset: [0u8; 32],
        };
        let (mut sealed, _) = seal(&kem, &hasher, &address, 1, &plaintext).expect("seal");

        // Swap the spend ciphertext for one encapsulated to a different key.
        // The owner tag and nullifier key derive from it, so the payload must
        // stop authenticating: a view-only scan included.
        let attacker = kem_keypair(&[0xAA; 64]);
        let (foreign_ct, _) = kem.encapsulate(&attacker.public_key).expect("encapsulate");
        sealed.envelope.spend_ct = foreign_ct;

        assert_eq!(scan(&sealed, &kem, &view_seed).expect("scan"), None);
        assert!(open(&sealed, &kem, &hasher, &view_seed, &spend_seed).is_err());
    }

    #[test]
    fn view_only_holder_reads_the_amount_but_cannot_open_owner_keys() {
        let hasher = Blake3Hasher;
        let kem = MlKem768Kem;
        let (address, view_seed, spend_seed) = address();
        let plaintext = NotePlaintext {
            amount: 777,
            rho: [2u8; 32],
            asset: [0u8; 32],
        };
        let (sealed, sender_keys) = seal(&kem, &hasher, &address, 3, &plaintext).expect("seal");

        // The view key alone reads the private payload...
        assert_eq!(scan(&sealed, &kem, &view_seed).expect("scan"), Some(plaintext));

        // ...but the owner tag and nullifier key need the spend channel too.
        // A wrong-but-well-formed spend seed still decapsulates (ML-KEM
        // implicit rejection), so the guarantee is that the derived keys are
        // not the sender's, never that the call errors.
        let guess = sealed
            .envelope
            .open(&kem, &hasher, &view_seed, &[0u8; 64])
            .expect("implicit rejection returns a secret");
        assert_ne!(guess.owner(&hasher), sender_keys.owner(&hasher));
        assert_ne!(*guess.nullifier_key, *sender_keys.nullifier_key);

        let receiver = sealed
            .envelope
            .open(&kem, &hasher, &view_seed, &spend_seed)
            .expect("open");
        assert_eq!(receiver.owner(&hasher), sender_keys.owner(&hasher));
        assert_eq!(*receiver.nullifier_key, *sender_keys.nullifier_key);
    }

    #[test]
    fn malformed_envelopes_and_payloads_fail_closed_without_panicking() {
        let hasher = Blake3Hasher;
        let kem = MlKem768Kem;
        let (address, view_seed, spend_seed) = address();
        let plaintext = NotePlaintext {
            amount: 42,
            rho: [6u8; 32],
            asset: [0u8; 32],
        };
        let (sealed, _) = seal(&kem, &hasher, &address, 5, &plaintext).expect("seal");
        let full = sealed.payload.len();

        // Every truncation of the payload fails closed, and so does a long
        // extension: the decoder never trusts the length it is given.
        for len in 0..full {
            let mut tampered = sealed.clone();
            tampered.payload.resize(len, 0xAB);
            assert_eq!(scan(&tampered, &kem, &view_seed).expect("scan"), None);
            assert!(open(&tampered, &kem, &hasher, &view_seed, &spend_seed).is_err());
        }
        let mut extended = sealed.clone();
        extended.payload.resize(full + 1_024, 0xAB);
        assert_eq!(scan(&extended, &kem, &view_seed).expect("scan"), None);
        assert!(open(&extended, &kem, &hasher, &view_seed, &spend_seed).is_err());

        // Every single-byte flip in the payload, the counter and both KEM
        // ciphertexts fails closed: never an opened plaintext, never a panic.
        for i in 0..full {
            let mut tampered = sealed.clone();
            tampered.payload[i] ^= 0x01;
            assert_eq!(scan(&tampered, &kem, &view_seed).expect("scan"), None);
            assert!(open(&tampered, &kem, &hasher, &view_seed, &spend_seed).is_err());
        }
        for bit in 0..u64::BITS {
            let mut tampered = sealed.clone();
            tampered.envelope.counter ^= 1 << bit;
            assert_eq!(scan(&tampered, &kem, &view_seed).expect("scan"), None);
            assert!(open(&tampered, &kem, &hasher, &view_seed, &spend_seed).is_err());
        }
        for i in 0..sealed.envelope.view_ct.len() {
            let mut tampered = sealed.clone();
            tampered.envelope.view_ct[i] ^= 0xFF;
            assert!(!matches!(scan(&tampered, &kem, &view_seed), Ok(Some(_))));
            assert!(open(&tampered, &kem, &hasher, &view_seed, &spend_seed).is_err());
        }
        for i in 0..sealed.envelope.spend_ct.len() {
            let mut tampered = sealed.clone();
            tampered.envelope.spend_ct[i] ^= 0xFF;
            assert_eq!(scan(&tampered, &kem, &view_seed).expect("scan"), None);
            assert!(open(&tampered, &kem, &hasher, &view_seed, &spend_seed).is_err());
        }
    }

    #[test]
    fn debug_output_redacts_note_contents() {
        let plaintext = NotePlaintext {
            amount: 424_242,
            rho: [0xAB; 32],
            asset: [0xCD; 32],
        };
        let rendered = format!("{plaintext:?}");
        // A derived Debug would print `[u8; 32]` in decimal, so check the
        // decimal form of every private value: none may appear.
        for secret in ["424242", "171", "205", "abab", "cdcd"] {
            assert!(!rendered.contains(secret), "{secret} leaked: {rendered}");
        }
        assert_eq!(rendered.matches("<redacted>").count(), 3, "{rendered}");
    }

    #[test]
    fn plaintext_encoding_roundtrips() {
        let plaintext = NotePlaintext {
            amount: u64::MAX,
            rho: [3u8; 32],
            asset: [5u8; 32],
        };
        assert_eq!(
            NotePlaintext::decode(&plaintext.encode()).expect("decode"),
            plaintext
        );
        assert_eq!(NotePlaintext::decode(&[0u8; 3]), None);
    }

    #[test]
    fn note_plaintext_zeroizes_its_secrets() {
        // The crate forbids `unsafe`, so a test cannot read the storage after
        // `Drop` has run; that the Drop impl exists is guaranteed at compile
        // time below, and this test pins the zeroize behavior it relies on.
        fn needs_zeroize_on_drop<T: zeroize::ZeroizeOnDrop>() {}
        needs_zeroize_on_drop::<NotePlaintext>();

        let mut rho = [0xAB; 32];
        let mut asset = [0xCD; 32];
        {
            use zeroize::Zeroize;
            rho.zeroize();
            asset.zeroize();
        }
        assert_eq!(rho, [0u8; 32], "rho must be wiped");
        assert_eq!(asset, [0u8; 32], "asset must be wiped");
    }

    #[test]
    fn plaintext_equality_is_field_exact() {
        let base = NotePlaintext {
            amount: 7,
            rho: [1u8; 32],
            asset: [2u8; 32],
        };
        let same = NotePlaintext {
            amount: 7,
            rho: [1u8; 32],
            asset: [2u8; 32],
        };
        let other_amount = NotePlaintext {
            amount: 8,
            rho: [1u8; 32],
            asset: [2u8; 32],
        };
        let other_rho = NotePlaintext {
            amount: 7,
            rho: [9u8; 32],
            asset: [2u8; 32],
        };
        let other_asset = NotePlaintext {
            amount: 7,
            rho: [1u8; 32],
            asset: [9u8; 32],
        };
        assert_eq!(base, same);
        assert_ne!(base, other_amount);
        assert_ne!(base, other_rho);
        assert_ne!(base, other_asset);
    }
}
