//! Deterministic mutation fuzzing for the note decoders.
//!
//! No fuzzing engine is available offline, so this is a seeded mutation loop
//! instead. The seed names the mutation sequence; the fixture's encapsulation
//! is randomized per run, so a failure reports the seed that generated it. It
//! extends the single-byte tamper sweep in the audit package (C8) to
//! multi-byte corruption, arbitrary payload lengths and malformed KEM
//! ciphertext lengths.
//!
//! Invariant under every mutation: `scan` and `open` never panic, and when
//! they do return a plaintext it is the original one: a mutated envelope can
//! never authenticate to a different note.

use drypt_crypto::{
    Blake3Hasher, MlKem768Kem, NotePlaintext, kem_keypair, open, scan, seal,
    seal::NOTE_PLAINTEXT_LEN,
};
use drypt_note::Address;

/// splitmix64: a tiny deterministic PRNG, so a failing case is reproduced by
/// its seed alone.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn byte(&mut self) -> u8 {
        (self.next() & 0xFF) as u8
    }
}

fn fixture() -> (Address, [u8; 64], [u8; 64], NotePlaintext, drypt_crypto::SealedNote) {
    let view_seed = [7u8; 64];
    let spend_seed = [9u8; 64];
    let view = kem_keypair(&view_seed);
    let spend = kem_keypair(&spend_seed);
    let address = Address {
        view_pk: view.public_key,
        spend_pk: spend.public_key,
    };
    let plaintext = NotePlaintext {
        amount: 1_234_567,
        rho: [0x42; 32],
        asset: [0x17; 32],
    };
    let (sealed, _) = seal(&MlKem768Kem, &Blake3Hasher, &address, 11, &plaintext)
        .expect("seal");
    (address, view_seed, spend_seed, plaintext, sealed)
}

/// Applies one random corruption: a byte flip somewhere, a resize of the
/// payload or a KEM ciphertext, or a burst of flips.
fn corrupt(rng: &mut Rng, sealed: &mut drypt_crypto::SealedNote) {
    match rng.below(4) {
        0 => {
            // A burst of flips across the payload and the envelope.
            for _ in 0..=rng.below(6) {
                match rng.below(4) {
                    0 => {
                        let i = rng.below(sealed.payload.len());
                        sealed.payload[i] ^= rng.byte();
                    }
                    1 => {
                        let i = rng.below(sealed.envelope.view_ct.len());
                        sealed.envelope.view_ct[i] ^= rng.byte();
                    }
                    2 => {
                        let i = rng.below(sealed.envelope.spend_ct.len());
                        sealed.envelope.spend_ct[i] ^= rng.byte();
                    }
                    _ => {
                        let bit = rng.below(u64::BITS as usize);
                        sealed.envelope.counter ^= 1 << bit;
                    }
                }
            }
        }
        1 => {
            // Arbitrary payload length, including empty and oversized.
            let len = rng.below(sealed.payload.len() + 32);
            sealed.payload.resize(len, rng.byte());
        }
        2 => {
            // Malformed KEM ciphertext lengths.
            let len = rng.below(sealed.envelope.view_ct.len() + 8);
            sealed.envelope.view_ct.resize(len, rng.byte());
            let len = rng.below(sealed.envelope.spend_ct.len() + 8);
            sealed.envelope.spend_ct.resize(len, rng.byte());
        }
        _ => {
            // Replace a whole field with random bytes.
            for i in 0..sealed.payload.len() {
                sealed.payload[i] = rng.byte();
            }
        }
    }
}

#[test]
fn mutated_notes_never_open_to_a_different_plaintext() {
    let (_address, view_seed, spend_seed, plaintext, sealed) = fixture();
    let hasher = Blake3Hasher;
    let kem = MlKem768Kem;

    // The untouched note opens, so a failure below is the mutation's.
    assert_eq!(
        scan(&sealed, &kem, &view_seed).expect("scan").as_ref(),
        Some(&plaintext)
    );

    for seed in 0..64u64 {
        let mut rng = Rng(seed);
        for _ in 0..24 {
            let mut tampered = sealed.clone();
            corrupt(&mut rng, &mut tampered);

            if let Ok(Some(scanned)) = scan(&tampered, &kem, &view_seed) {
                assert_eq!(scanned, plaintext, "seed {seed}: scan accepted a mutation");
            }
            if let Ok((opened, keys)) =
                open(&tampered, &kem, &hasher, &view_seed, &spend_seed)
            {
                assert_eq!(opened, plaintext, "seed {seed}: open accepted a mutation");
                let (_, sender_keys) =
                    open(&sealed, &kem, &hasher, &view_seed, &spend_seed).expect("open");
                assert_eq!(
                    keys.owner(&hasher),
                    sender_keys.owner(&hasher),
                    "seed {seed}: a mutation changed the owner"
                );
            }
        }
    }
}

#[test]
fn plaintext_decode_accepts_exactly_the_canonical_length() {
    let mut rng = Rng(0xF0);
    for _ in 0..2_000 {
        let len = rng.below(NOTE_PLAINTEXT_LEN * 2 + 1);
        let bytes: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
        let decoded = NotePlaintext::decode(&bytes);
        assert_eq!(
            decoded.is_some(),
            len == NOTE_PLAINTEXT_LEN,
            "length {len} must decode iff it is canonical"
        );
        if let Some(plaintext) = decoded {
            assert_eq!(plaintext.encode().as_slice(), bytes.as_slice());
        }
    }
}
