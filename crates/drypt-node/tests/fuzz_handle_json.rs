//! Seeded mutation fuzzing for the node's JSON facade.
//!
//! `handle_json` is the single string-in, string-out surface shared by the
//! HTTP server, the wasm bindings and the Tauri commands, so hostile input
//! must never panic the node and every answer must decode as a contract
//! [`Response`]. Mutations are deterministic: the seed names the sequence.

use drypt_node::Node;
use drypt_rpc::{decode_response, Response};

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

fn hex(bytes: [u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0xF) as usize] as char);
    }
    out
}

/// Every method in the contract, plus input that is not a request at all.
fn corpus() -> Vec<String> {
    let id = hex([0x11; 32]);
    vec![
        r#"{"method":"status"}"#.into(),
        format!(r#"{{"method":"note","params":{{"commitment":"{id}"}}}}"#),
        r#"{"method":"block","params":{"height":1}}"#.into(),
        r#"{"method":"blocks","params":{"from":1,"count":10}}"#.into(),
        format!(r#"{{"method":"nullifier","params":{{"nullifier":"{id}"}}}}"#),
        r#"{"method":"assets"}"#.into(),
        format!(r#"{{"method":"asset","params":{{"id":"{id}"}}}}"#),
        format!(r#"{{"method":"draft","params":{{"notes":["{id}"],"nullifiers":[]}}}}"#),
        r#"{"method":"submit","params":{"block":"0102"}}"#.into(),
        r#"{"method":"teleport"}"#.into(),
        String::new(),
        "{".into(),
        "[1,2,3]".into(),
        "null".into(),
    ]
}

/// Mutates one request text: a byte flip, an insertion, a deletion, a
/// truncation, or a duplicated slice.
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

fn answer(node: &mut Node, request: &str) {
    let raw = node.handle_json(request);
    decode_response(&raw)
        .unwrap_or_else(|error| panic!("answer is not a contract response: {error}\nrequest: {request:?}\nanswer: {raw}"));
}

#[test]
fn mutated_requests_never_panic_and_always_answer_with_a_response() {
    for seed in 0..64u64 {
        let mut rng = Rng(seed);
        for request in corpus() {
            for _ in 0..16 {
                let mut raw = request.clone().into_bytes();
                corrupt(&mut rng, &mut raw);
                let text = String::from_utf8_lossy(&raw).into_owned();
                // A fresh node per call: a mutated submit must not leak state
                // into the next case.
                answer(&mut Node::new(), &text);
            }
        }
    }
}

#[test]
fn hostile_shapes_are_answered_not_fatal() {
    let mut node = Node::new();
    // Deep nesting: serde's recursion limit turns this into a parse error.
    let deep = "[".repeat(100_000);
    answer(&mut node, &deep);
    // A very large string body.
    let huge = format!(r#"{{"method":"note","params":{{"commitment":"{}"}}}}"#, "0".repeat(1 << 20));
    answer(&mut node, &huge);
    // Invalid UTF-8 in the input is handled by the caller; invalid escapes are
    // the parser's job.
    answer(&mut node, r#"{"method":"note","params":{"commitment":"\uD800"}}"#);
    // Duplicate keys: the last one wins, no panic.
    answer(&mut node, r#"{"method":"status","method":"assets"}"#);
}

#[test]
fn a_mutated_block_never_advances_the_chain() {
    // Submit accepts only a canonically encoded block; mutated hex is either a
    // parse error or a rejected block, never a state change.
    let mut source = Node::new();
    let drafted = match decode_response(
        &source.handle_json(&format!(
            r#"{{"method":"draft","params":{{"notes":["{}"],"nullifiers":[],"mints":[],"renounces":[]}}}}"#,
            hex([7u8; 32])
        )),
    )
    .expect("draft response")
    {
        Response::Drafted { block, .. } => block,
        other => panic!("expected draft, got {other:?}"),
    };

    let mut rng = Rng(0xB10C);
    for _ in 0..256 {
        let mut raw = drafted.clone().into_bytes();
        corrupt(&mut rng, &mut raw);
        let mutated = String::from_utf8_lossy(&raw).into_owned();
        // Hex is case-insensitive, so a case-only mutation is the same block.
        if mutated.eq_ignore_ascii_case(&drafted) {
            continue;
        }
        let mut node = Node::new();
        let request = format!(r#"{{"method":"submit","params":{{"block":"{mutated}"}}}}"#);
        let response = decode_response(&node.handle_json(&request)).expect("response");
        if let Response::Submitted { .. } = response {
            panic!("a mutated block was accepted: {mutated}");
        }
        assert_eq!(
            decode_response(&node.handle_json(r#"{"method":"status"}"#))
                .map(|response| match response {
                    Response::Status(status) => status.height,
                    other => panic!("expected status, got {other:?}"),
                })
                .expect("status"),
            0,
            "a mutated block advanced the chain"
        );
    }
}
