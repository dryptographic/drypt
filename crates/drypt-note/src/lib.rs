//! drypt-note: what a note is, who can open it, and how it is spent.
//!
//! A note is a commitment to `(amount, owner, rho, policy)`. The owner tag is
//! derived from a one-time key seeded by two KEM shared secrets: one sealed to
//! the recipient's *view* key and one to their *spend* key. A view-only holder
//! can open the envelope but cannot derive the owner tag or nullifier key, which
//! is the post-quantum analogue of Monero's view/spend split.
//!
//! The crate is generic over [`NoteHasher`] and [`Kem`]; `drypt-crypto` supplies
//! ML-KEM-768 and BLAKE3 in production, while tests use deliberately
//! non-cryptographic stand-ins so the protocol logic is exercised on its own.

#![forbid(unsafe_code)]

use zeroize::Zeroizing;

/// A 32-byte hash output.
pub type Node = [u8; 32];

pub const DOMAIN_OTPK_SEED: &[u8] = b"drypt/note/otpk-seed/v0";
pub const DOMAIN_OTPK: &[u8] = b"drypt/note/otpk/v0";
pub const DOMAIN_OWNER: &[u8] = b"drypt/note/owner/v0";
pub const DOMAIN_NULLIFIER_KEY: &[u8] = b"drypt/note/nullifier-key/v0";
pub const DOMAIN_COMMITMENT: &[u8] = b"drypt/note/commitment/v0";
pub const DOMAIN_NULLIFIER: &[u8] = b"drypt/note/nullifier/v0";

/// Domain-separated hash used throughout the note protocol.
pub trait NoteHasher {
    fn hash(&self, domain: &[u8], parts: &[&[u8]]) -> Node;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KemError {
    InvalidPublicKey,
    InvalidSecretKey,
    InvalidCiphertext,
}

impl core::fmt::Display for KemError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidPublicKey => f.write_str("invalid KEM public key"),
            Self::InvalidSecretKey => f.write_str("invalid KEM secret key"),
            Self::InvalidCiphertext => f.write_str("invalid KEM ciphertext"),
        }
    }
}

impl std::error::Error for KemError {}

/// Byte-oriented key encapsulation, implemented by ML-KEM-768 in `drypt-crypto`.
pub trait Kem {
    fn public_key_len(&self) -> usize;
    fn ciphertext_len(&self) -> usize;
    fn encapsulate(&self, public_key: &[u8]) -> Result<(Vec<u8>, Zeroizing<Vec<u8>>), KemError>;
    fn decapsulate(
        &self,
        secret_key: &[u8],
        ciphertext: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, KemError>;
}

/// A shielded note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub amount: u64,
    pub owner: Node,
    pub rho: Node,
    pub policy: Node,
}

impl Note {
    /// Build a note addressed to `keys`.
    pub fn addressed(
        amount: u64,
        keys: &NoteKeys,
        rho: Node,
        policy: Node,
        hasher: &impl NoteHasher,
    ) -> Self {
        Self {
            amount,
            owner: keys.owner(hasher),
            rho,
            policy,
        }
    }

    /// The leaf committed into the ledger's note tree.
    pub fn commitment(&self, hasher: &impl NoteHasher) -> Node {
        hasher.hash(
            DOMAIN_COMMITMENT,
            &[
                &self.amount.to_le_bytes(),
                &self.owner,
                &self.rho,
                &self.policy,
            ],
        )
    }

    /// The double-spend tag revealed when the note is spent.
    pub fn nullifier(&self, nullifier_key: &Node, hasher: &impl NoteHasher) -> Node {
        hasher.hash(DOMAIN_NULLIFIER, &[nullifier_key, &self.rho])
    }
}

/// Where to send funds: a view KEM key and a spend KEM key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub view_pk: Vec<u8>,
    pub spend_pk: Vec<u8>,
}

/// The two KEM ciphertexts a sender publishes for each note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub view_ct: Vec<u8>,
    pub spend_ct: Vec<u8>,
    pub counter: u64,
}

/// Secrets a recipient recovers from an [`Envelope`].
#[derive(Clone)]
pub struct NoteKeys {
    /// One-time public key material committed to by the note's owner tag.
    pub otpk: Node,
    /// Seed behind `otpk` and the nullifier key.
    pub otpk_seed: Zeroizing<Node>,
    /// Key that authorises spending by deriving the nullifier.
    pub nullifier_key: Zeroizing<Node>,
}

impl NoteKeys {
    /// The owner tag embedded in the note.
    pub fn owner(&self, hasher: &impl NoteHasher) -> Node {
        hasher.hash(DOMAIN_OWNER, &[&self.otpk])
    }
}

impl core::fmt::Debug for NoteKeys {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NoteKeys")
            .field("otpk", &self.otpk)
            .finish_non_exhaustive()
    }
}

/// Derive one-time note keys from the two shared secrets.
pub fn derive_keys(
    hasher: &impl NoteHasher,
    view_secret: &[u8],
    spend_secret: &[u8],
    counter: u64,
) -> NoteKeys {
    let seed = hasher.hash(
        DOMAIN_OTPK_SEED,
        &[view_secret, spend_secret, &counter.to_le_bytes()],
    );
    let otpk = hasher.hash(DOMAIN_OTPK, &[&seed]);
    let nullifier_key = hasher.hash(DOMAIN_NULLIFIER_KEY, &[&seed]);
    NoteKeys {
        otpk,
        otpk_seed: Zeroizing::new(seed),
        nullifier_key: Zeroizing::new(nullifier_key),
    }
}

impl Address {
    /// Encapsulate to this address and derive the sender-side note keys.
    pub fn seal(
        &self,
        kem: &impl Kem,
        hasher: &impl NoteHasher,
        counter: u64,
    ) -> Result<(Envelope, NoteKeys), KemError> {
        let (view_ct, view_secret) = kem.encapsulate(&self.view_pk)?;
        let (spend_ct, spend_secret) = kem.encapsulate(&self.spend_pk)?;
        let keys = derive_keys(hasher, &view_secret, &spend_secret, counter);
        Ok((
            Envelope {
                view_ct,
                spend_ct,
                counter,
            },
            keys,
        ))
    }
}

impl Envelope {
    /// Full open: requires both the view and the spend secret keys.
    pub fn open(
        &self,
        kem: &impl Kem,
        hasher: &impl NoteHasher,
        view_sk: &[u8],
        spend_sk: &[u8],
    ) -> Result<NoteKeys, KemError> {
        let view_secret = kem.decapsulate(view_sk, &self.view_ct)?;
        let spend_secret = kem.decapsulate(spend_sk, &self.spend_ct)?;
        Ok(derive_keys(
            hasher,
            &view_secret,
            &spend_secret,
            self.counter,
        ))
    }

    /// View-only open: recovers the shared secret used to read amounts,
    /// without the ability to derive the owner tag or nullifier key.
    pub fn view_secret(
        &self,
        kem: &impl Kem,
        view_sk: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, KemError> {
        kem.decapsulate(view_sk, &self.view_ct)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, Default)]
    struct TestHasher;

    fn mix(domain: &[u8], parts: &[&[u8]]) -> Node {
        let mut state: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in domain.iter().chain(parts.iter().flat_map(|p| p.iter())) {
            state ^= u64::from(*byte);
            state = state.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let mut out = [0u8; 32];
        for chunk in out.chunks_mut(8) {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            chunk.copy_from_slice(&z.to_le_bytes());
        }
        out
    }

    impl NoteHasher for TestHasher {
        fn hash(&self, domain: &[u8], parts: &[&[u8]]) -> Node {
            mix(domain, parts)
        }
    }

    /// XOR stand-in. Not a KEM. Protocol-shape tests only.
    struct ToyKem;

    impl Kem for ToyKem {
        fn public_key_len(&self) -> usize {
            16
        }
        fn ciphertext_len(&self) -> usize {
            16
        }
        fn encapsulate(
            &self,
            public_key: &[u8],
        ) -> Result<(Vec<u8>, Zeroizing<Vec<u8>>), KemError> {
            if public_key.len() != 16 {
                return Err(KemError::InvalidPublicKey);
            }
            let ct: Vec<u8> = public_key
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ 0xa5 ^ (i as u8))
                .collect();
            let secret = mix(b"toy-ss", &[&ct, public_key]);
            Ok((ct, Zeroizing::new(secret.to_vec())))
        }
        fn decapsulate(
            &self,
            secret_key: &[u8],
            ciphertext: &[u8],
        ) -> Result<Zeroizing<Vec<u8>>, KemError> {
            if secret_key.len() != 16 || ciphertext.len() != 16 {
                return Err(KemError::InvalidCiphertext);
            }
            let public_key: Vec<u8> = ciphertext
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ 0xa5 ^ (i as u8))
                .collect();
            if public_key != secret_key {
                return Err(KemError::InvalidSecretKey);
            }
            let secret = mix(b"toy-ss", &[ciphertext, secret_key]);
            Ok(Zeroizing::new(secret.to_vec()))
        }
    }

    fn address() -> (Address, Vec<u8>, Vec<u8>) {
        let view_sk = vec![7u8; 16];
        let spend_sk = vec![9u8; 16];
        (
            Address {
                view_pk: view_sk.clone(),
                spend_pk: spend_sk.clone(),
            },
            view_sk,
            spend_sk,
        )
    }

    #[test]
    fn seal_open_roundtrip() {
        let hasher = TestHasher;
        let kem = ToyKem;
        let (address, view_sk, spend_sk) = address();
        let (envelope, sender_keys) = address.seal(&kem, &hasher, 42).expect("seal");
        let receiver_keys = envelope
            .open(&kem, &hasher, &view_sk, &spend_sk)
            .expect("open");
        assert_eq!(sender_keys.otpk, receiver_keys.otpk);
        assert_eq!(sender_keys.owner(&hasher), receiver_keys.owner(&hasher));
        assert_eq!(*sender_keys.nullifier_key, *receiver_keys.nullifier_key);
    }

    #[test]
    fn counter_domain_separates_notes() {
        let hasher = TestHasher;
        let kem = ToyKem;
        let (address, _, _) = address();
        let (_, a) = address.seal(&kem, &hasher, 1).expect("seal");
        let (_, b) = address.seal(&kem, &hasher, 2).expect("seal");
        assert_ne!(a.otpk, b.otpk);
        assert_ne!(a.owner(&hasher), b.owner(&hasher));
    }

    #[test]
    fn view_only_holder_opens_view_secret_but_not_owner() {
        let hasher = TestHasher;
        let kem = ToyKem;
        let (address, view_sk, spend_sk) = address();
        let (envelope, keys) = address.seal(&kem, &hasher, 7).expect("seal");

        // The view key opens the view channel; the spend key does not.
        assert!(envelope.view_secret(&kem, &view_sk).is_ok());
        assert!(envelope.view_secret(&kem, &spend_sk).is_err());

        // Without the spend key the owner tag cannot be derived.
        assert!(envelope.open(&kem, &hasher, &view_sk, &[0u8; 16]).is_err());

        // With both keys the receiver sees exactly what the sender saw.
        let full = envelope
            .open(&kem, &hasher, &view_sk, &spend_sk)
            .expect("open");
        assert_eq!(full.owner(&hasher), keys.owner(&hasher));
        assert_eq!(*full.nullifier_key, *keys.nullifier_key);
    }

    #[test]
    fn commitment_binds_every_field() {
        let hasher = TestHasher;
        let base = Note {
            amount: 10,
            owner: [1u8; 32],
            rho: [2u8; 32],
            policy: [3u8; 32],
        };
        let mut variants = Vec::new();
        for mutate in 0..4 {
            let mut n = base.clone();
            match mutate {
                0 => n.amount += 1,
                1 => n.owner = [9u8; 32],
                2 => n.rho = [9u8; 32],
                _ => n.policy = [9u8; 32],
            }
            variants.push(n.commitment(&hasher));
        }
        let c = base.commitment(&hasher);
        for v in variants {
            assert_ne!(c, v);
        }
    }

    #[test]
    fn nullifier_depends_on_key_and_rho() {
        let hasher = TestHasher;
        let note = Note {
            amount: 1,
            owner: [1u8; 32],
            rho: [2u8; 32],
            policy: [0u8; 32],
        };
        let a = note.nullifier(&[5u8; 32], &hasher);
        let b = note.nullifier(&[6u8; 32], &hasher);
        let mut other = note.clone();
        other.rho = [7u8; 32];
        assert_ne!(a, b);
        assert_ne!(a, other.nullifier(&[5u8; 32], &hasher));
    }

    #[test]
    fn addressed_note_matches_receiver() {
        let hasher = TestHasher;
        let kem = ToyKem;
        let (address, view_sk, spend_sk) = address();
        let (envelope, sender_keys) = address.seal(&kem, &hasher, 3).expect("seal");
        let note = Note::addressed(500, &sender_keys, [4u8; 32], [0u8; 32], &hasher);
        let receiver = envelope
            .open(&kem, &hasher, &view_sk, &spend_sk)
            .expect("open");
        let received = Note::addressed(500, &receiver, [4u8; 32], [0u8; 32], &hasher);
        assert_eq!(note, received);
        assert_eq!(
            note.nullifier(&receiver.nullifier_key, &hasher),
            received.nullifier(&receiver.nullifier_key, &hasher)
        );
    }
}
