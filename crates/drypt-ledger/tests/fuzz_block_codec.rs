//! Deterministic mutation fuzzing for the canonical block codec.
//!
//! No fuzzing engine is available offline, so this is a seeded mutation loop
//! instead: the seed names the mutation sequence, so a failure is reproduced
//! by its seed alone. Blocks arrive from the network and from the durable log,
//! so `Block::decode` is a hostile-input surface.
//!
//! Invariants under every mutation:
//! - `decode` never panics;
//! - when it accepts, the input was canonical: re-encoding the decoded block
//!   reproduces the input byte for byte, so decode can never normalize two
//!   distinct inputs to the same block;
//! - a count prefix of `u32::MAX` fails without allocating for it.

use drypt_ledger::{Block, Header};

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

fn sample() -> Block {
    Block {
        header: Header {
            height: 7,
            prev: [1u8; 32],
            notes_root: [2u8; 32],
            nullifier_root: [3u8; 32],
            issuance_root: [4u8; 32],
            amm_root: [5u8; 32],
            chain_id: [9u8; 32],
            validators_root: [0u8; 32],
            producer: [0u8; 32],
        },
        notes: vec![[4u8; 32], [5u8; 32]],
        nullifiers: vec![[6u8; 32]],
        mints: vec![vec![7u8; 5], vec![8u8; 9]],
        renounces: vec![vec![6u8; 3]],
        amm: vec![vec![9u8; 4]],
        validator_changes: vec![],
        producer_key: Vec::new(),
        seal: Vec::new(),
    }
}

/// Offset of the notes count: the header, then a `u32` length.
const NOTES_COUNT: usize = drypt_ledger::HEADER_LEN;

/// Applies one random corruption: a byte flip, a truncation, appended bytes, a
/// burst of flips, or a hostile length prefix.
fn corrupt(rng: &mut Rng, raw: &mut Vec<u8>) {
    match rng.below(5) {
        0 => {
            let i = rng.below(raw.len());
            raw[i] ^= rng.byte();
        }
        1 => {
            let len = rng.below(raw.len());
            raw.truncate(len);
        }
        2 => {
            for _ in 0..=rng.below(8) {
                raw.push(rng.byte());
            }
        }
        3 => {
            // A length prefix the payload cannot possibly hold.
            let i = NOTES_COUNT + rng.below(raw.len() - NOTES_COUNT + 1);
            if i + 4 <= raw.len() {
                let huge = (u32::MAX - rng.below(4) as u32).to_le_bytes();
                raw[i..i + 4].copy_from_slice(&huge);
            }
        }
        _ => {
            for _ in 0..=rng.below(6) {
                let i = rng.below(raw.len());
                raw[i] ^= rng.byte();
            }
        }
    }
}

#[test]
fn mutated_blocks_never_panic_and_decode_only_canonical_input() {
    let canonical = sample().encode();
    assert_eq!(Block::decode(&canonical).expect("decode"), sample());

    for seed in 0..64u64 {
        let mut rng = Rng(seed);
        for _ in 0..24 {
            let mut raw = canonical.clone();
            corrupt(&mut rng, &mut raw);

            if let Ok(block) = Block::decode(&raw) {
                assert_eq!(
                    block.encode(),
                    raw,
                    "seed {seed}: decode accepted a non-canonical encoding"
                );
            }
        }
    }
}

#[test]
fn a_hostile_count_prefix_fails_without_allocating_for_it() {
    let mut raw = sample().encode();
    raw[NOTES_COUNT..NOTES_COUNT + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Block::decode(&raw).is_err());
}

#[test]
fn every_prefix_is_truncated_and_every_suffix_is_trailing_data() {
    let canonical = sample().encode();
    for end in 0..canonical.len() {
        assert!(Block::decode(&canonical[..end]).is_err(), "prefix {end}");
    }
    for extra in 1..=8 {
        let mut raw = canonical.clone();
        raw.extend(std::iter::repeat_n(0u8, extra));
        assert!(Block::decode(&raw).is_err(), "suffix {extra}");
    }
}
