//! Known-answer vectors for the note protocol.
//!
//! These pin the v0 hash framing, key derivation, commitments and the
//! deterministic ML-DSA encoding. A failure means a protocol-visible value
//! changed: that is a breaking change and must bump the `v0` domain strings.
//! ML-KEM vectors are absent by design: encapsulation is randomized.

use drypt_crypto::{
    Blake3Hasher, dsa_verify, hash_parts,
    pq::{DSA_SEED_LEN, dsa_sign, dsa_verifying_key},
};
use drypt_note::{Note, derive_keys};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn hash_framing_vector() {
    assert_eq!(
        hex(&hash_parts(
            b"drypt/kat/v0",
            &[b"", b"\x00\x01\xff", b"drypt"]
        )),
        "711a08302ca3e3606c57ccd7076c7a300d4abb82e472ea3d589847aa1869af94"
    );
}

#[test]
fn note_key_vectors() {
    let hasher = Blake3Hasher;
    let keys = derive_keys(&hasher, &[0x11; 32], &[0x22; 32], 42);
    assert_eq!(
        hex(&keys.otpk),
        "6fe8c5d9f8cf8f4026435bfbcbb1b9fc978fcb0eb9deeca66acaddf3a45485e1"
    );
    assert_eq!(
        hex(&keys.otpk_seed[..]),
        "860ccdca874e87ce3efed6a9e9a345da6b6c12cc0d9100020b36ff7903c751de"
    );
    assert_eq!(
        hex(&keys.nullifier_key[..]),
        "970ad4e92ba95bd58062d4b9b61fcd9e75f95a0d4a5088834f17e1b71fcf84d4"
    );
    assert_eq!(
        hex(&keys.owner(&hasher)),
        "8bf8f27ca082b64ecbbb3f5a12c4972095a44750b0db0d56f00b5e87ee2d466b"
    );
}

#[test]
fn note_commitment_and_nullifier_vectors() {
    let hasher = Blake3Hasher;
    let note = Note {
        amount: 1234,
        owner: [0x33; 32],
        rho: [0x44; 32],
        policy: [0x55; 32],
    };
    assert_eq!(
        hex(&note.commitment(&hasher)),
        "6261bbce7355bf71fedac74bb93d8739b2cca4edb7633381870600ed1c504ad8"
    );
    assert_eq!(
        hex(&note.nullifier(&[0x66; 32], &hasher)),
        "e9e0e1e92470a3a00ba85ee82940ffe41a6c79be8a182615c3bdedd117c3d511"
    );
}

#[test]
fn ml_dsa_65_vector() {
    let seed = [7u8; DSA_SEED_LEN];
    let vk = dsa_verifying_key(&seed);
    let sig = dsa_sign(&seed, b"drypt/kat/v0");
    assert_eq!(vk.len(), 1952);
    assert_eq!(
        hex(blake3::hash(&vk).as_bytes()),
        "b470b86b94891081659c41ca43129ca4fd136cd247ecbd0b9d3f037f5215fedd"
    );
    assert_eq!(sig.len(), 3309);
    assert_eq!(
        hex(blake3::hash(&sig).as_bytes()),
        "40431c00f5f626f54583183ac84f3ed59e500f7753254d520a12eeac1fa01a73"
    );
    assert!(dsa_verify(&vk, b"drypt/kat/v0", &sig));
}
