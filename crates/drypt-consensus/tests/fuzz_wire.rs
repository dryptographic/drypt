//! Deterministic mutation fuzzing for the peer wire codec.
//!
//! Frames arrive from untrusted peers over TCP, so `decode_message` is a
//! hostile-input surface. No fuzzing engine is available offline, so this is a
//! seeded mutation loop: the seed names the mutation sequence.
//!
//! Invariants under every mutation:
//! - `decode_message` never panics;
//! - when it accepts, the payload was canonical: re-encoding the decoded
//!   message reproduces the input byte for byte;
//! - an oversized length prefix is rejected before any buffer is allocated
//!   for it.

use std::io::Write;
use std::net::TcpListener;
use std::time::Duration;

use drypt_consensus::{Connection, Head, Message, decode_message, encode_message};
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

fn sample_block() -> Block {
    Block {
        header: Header {
            height: 3,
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
        mints: vec![vec![7u8; 5]],
        renounces: vec![vec![6u8; 3]],
        amm: vec![vec![9u8; 4]],
        validator_changes: vec![],
        producer_key: Vec::new(),
        seal: Vec::new(),
    }
}

fn corpus() -> Vec<Vec<u8>> {
    vec![
        encode_message(&Message::Head(Head {
            height: 42,
            id: [3u8; 32],
        })),
        encode_message(&Message::Get([5u8; 32])),
        encode_message(&Message::Block(sample_block())),
    ]
}

/// Mutates one payload: a byte flip, an insertion, a deletion, a truncation,
/// or a duplicated slice.
fn corrupt(rng: &mut Rng, raw: &mut Vec<u8>) {
    if raw.is_empty() {
        raw.push(rng.byte());
        return;
    }
    match rng.below(5) {
        0 => {
            let i = rng.below(raw.len());
            raw[i] ^= rng.byte();
        }
        1 => {
            let i = rng.below(raw.len() + 1);
            raw.insert(i, rng.byte());
        }
        2 => {
            let i = rng.below(raw.len());
            raw.remove(i);
        }
        3 => {
            let len = rng.below(raw.len() + 1);
            raw.truncate(len);
        }
        _ => {
            let start = rng.below(raw.len());
            let len = rng.below(raw.len() - start + 1);
            let slice: Vec<u8> = raw[start..start + len].to_vec();
            let at = rng.below(raw.len() + 1);
            raw.splice(at..at, slice);
        }
    }
}

#[test]
fn mutated_payloads_never_panic_and_decode_only_canonical_messages() {
    for seed in 0..64u64 {
        let mut rng = Rng(seed);
        for payload in corpus() {
            for _ in 0..24 {
                let mut raw = payload.clone();
                corrupt(&mut rng, &mut raw);
                if let Ok(message) = decode_message(&raw) {
                    assert_eq!(
                        encode_message(&message),
                        raw,
                        "seed {seed}: decode accepted a non-canonical payload"
                    );
                }
            }
        }
    }
}

#[test]
fn an_oversized_length_prefix_is_rejected_without_allocating() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        stream
            .write_all(&u32::MAX.to_le_bytes())
            .expect("length prefix");
        // Hold the link open so the reader sees the prefix, not an EOF.
        std::thread::sleep(Duration::from_millis(50));
    });

    let mut client = Connection::connect(addr).expect("connect");
    client
        .set_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let error = client.recv().expect_err("an oversized frame is rejected");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    server.join().expect("server thread");
}

#[test]
fn an_empty_or_short_frame_is_an_error_not_a_panic() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        // A zero-length frame, then a frame that promises more than it sends.
        stream.write_all(&0u32.to_le_bytes()).expect("empty frame");
        stream
            .write_all(&100u32.to_le_bytes())
            .expect("short frame prefix");
        stream.write_all(&[1, 2, 3]).expect("short frame body");
    });

    let mut client = Connection::connect(addr).expect("connect");
    client
        .set_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let empty = client.recv().expect_err("an empty frame is invalid");
    assert_eq!(empty.kind(), std::io::ErrorKind::InvalidData);
    let short = client.recv().expect_err("a short frame is invalid");
    assert_eq!(short.kind(), std::io::ErrorKind::UnexpectedEof);
    server.join().expect("server thread");
}
