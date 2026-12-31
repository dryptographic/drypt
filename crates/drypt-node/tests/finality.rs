//! Attested finality through the node's contract and its data directory.
//!
//! The library tests pin the tracker itself; this file pins what a client can
//! actually do: relay attestations over the JSON contract, watch a quorum
//! finalize a block, and find that head again after a restart.

use drypt_consensus::{Attestation, Certificate, ValidatorSet};
use drypt_crypto::dsa_verifying_key;
use drypt_node::{Node, producer_commitment};
use drypt_rpc::{Request, Response, Status, decode_response};
use std::path::PathBuf;

/// A per-test data directory, cleared first so a rerun starts clean.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("drypt-finality-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn draft(node: &mut Node) -> String {
    match node.handle(Request::Draft {
        notes: Vec::new(),
        nullifiers: Vec::new(),
        mints: Vec::new(),
        renounces: Vec::new(),
        amm: Vec::new(),
    }) {
        Response::Drafted { block, .. } => block,
        other => panic!("a draft was expected, got {other:?}"),
    }
}

fn status(node: &mut Node) -> Status {
    match node.handle(Request::Status) {
        Response::Status(status) => status,
        other => panic!("a status was expected, got {other:?}"),
    }
}

#[test]
fn a_relayed_attestation_completes_the_quorum_and_the_head_survives_a_restart() {
    let chain = [3u8; 32];
    let mut keys = [
        (dsa_verifying_key(&[1u8; 32]), [1u8; 32]),
        (dsa_verifying_key(&[2u8; 32]), [2u8; 32]),
    ];
    // Turns rotate in the sorted commitment order, so height 1 belongs to the
    // larger commitment: the other validator's attestation is the relayed one.
    keys.sort_by_key(|entry| producer_commitment(&entry.0));
    let (other_key, other_seed) = &keys[0];
    let (owner_key, owner_seed) = &keys[1];

    let dir = scratch("restart");
    let mut node = Node::open_with_chain(&dir, chain).expect("open");
    node.set_producers(vec![owner_key.clone(), other_key.clone()]);
    node.set_producer_seed(Some(*owner_seed));
    let block = draft(&mut node);
    assert!(matches!(
        node.handle(Request::Submit { block }),
        Response::Submitted { .. }
    ));
    // The producer's own attestation is one of two: no quorum, no head.
    assert_eq!(status(&mut node).finalized_height, None);

    let height = node.height();
    let attestation = Attestation::sign(chain, node.ledger().tip(), height, other_seed);
    match node.handle(Request::Attest {
        attestation: hex::encode(attestation.encode()),
    }) {
        Response::Attested {
            height: named,
            finalized_height,
        } => {
            assert_eq!(named, height);
            assert_eq!(finalized_height, Some(height));
        }
        other => panic!("an attested answer was expected, got {other:?}"),
    }
    // The certificate behind the head is exposed and re-verifies on its own:
    // a peer trusts the attestations, never the node that carried them.
    let raw = match node.handle(Request::Certificate) {
        Response::Certificate {
            certificate: Some(raw),
        } => raw,
        other => panic!("a certificate was expected, got {other:?}"),
    };
    let bytes = hex::decode(&raw).expect("hex");
    let certificate = Certificate::decode(&bytes).expect("decode");
    assert_eq!(certificate.height, height);
    assert_eq!(certificate.block, node.ledger().tip());
    let validators = ValidatorSet::new(vec![owner_key.clone(), other_key.clone()]);
    assert!(certificate.verify(&validators, &chain));
    drop(node);

    let mut reopened = Node::open_with_chain(&dir, chain).expect("reopen");
    assert_eq!(status(&mut reopened).finalized_height, Some(height));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finalizing_a_block_below_the_tip_keeps_the_chain_usable() {
    let chain = [3u8; 32];
    let keys = [
        (dsa_verifying_key(&[1u8; 32]), [1u8; 32]),
        (dsa_verifying_key(&[2u8; 32]), [2u8; 32]),
    ];
    let mut sorted = keys.clone();
    sorted.sort_by_key(|entry| producer_commitment(&entry.0));
    let (low_key, low_seed) = sorted[0].clone();
    let (high_key, high_seed) = sorted[1].clone();

    let dir = scratch("finalize-below-tip");
    let mut node = Node::open_with_chain(&dir, chain).expect("open");
    node.set_producers(vec![low_key.clone(), high_key.clone()]);
    // Height 1 belongs to the larger commitment, height 2 to the smaller one.
    node.set_producer_seed(Some(high_seed));
    let first = draft(&mut node);
    assert!(matches!(
        node.handle(Request::Submit { block: first }),
        Response::Submitted { .. }
    ));
    let tip1 = node.ledger().tip();
    node.set_producer_seed(Some(low_seed));
    let second = draft(&mut node);
    assert!(matches!(
        node.handle(Request::Submit { block: second }),
        Response::Submitted { .. }
    ));
    assert_eq!(node.height(), 2);

    // A quorum for block 1 arrives while the tip is already block 2. Finality
    // must never prune the block the chain has built on.
    let attestation = Attestation::sign(chain, tip1, 1, &low_seed);
    match node.handle(Request::Attest {
        attestation: hex::encode(attestation.encode()),
    }) {
        Response::Attested {
            height,
            finalized_height,
        } => {
            assert_eq!(height, 1);
            assert_eq!(finalized_height, Some(1));
        }
        other => panic!("an attested answer was expected, got {other:?}"),
    }
    assert_eq!(node.height(), 2);
    match node.handle(Request::Block { height: 2 }) {
        Response::Block(Some(block)) => assert_eq!(block.height, 2),
        other => panic!("block 2 must still be readable, got {other:?}"),
    }
    // Height 3 is the larger commitment's turn again.
    node.set_producer_seed(Some(high_seed));
    let third = draft(&mut node);
    assert!(matches!(
        node.handle(Request::Submit { block: third }),
        Response::Submitted { .. }
    ));
    assert_eq!(node.height(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_malformed_attestation_is_a_parameter_error_not_a_panic() {
    let mut node = Node::new();
    let answer: Response = decode_response(
        &node.handle_json(r#"{"method":"attest","params":{"attestation":"zz"}}"#),
    )
    .expect("a contract response");
    match answer {
        Response::Error(error) => assert_eq!(error.code, -32602),
        other => panic!("an error was expected, got {other:?}"),
    }
}

#[test]
fn an_attestation_for_a_block_the_node_does_not_hold_is_ignored() {
    let chain = [5u8; 32];
    let seed = [9u8; 32];
    let mut node = Node::new_with_chain(chain);
    node.set_producers(vec![dsa_verifying_key(&seed)]);
    let attestation = Attestation::sign(chain, [0xAA; 32], 1, &seed);
    match node.handle(Request::Attest {
        attestation: hex::encode(attestation.encode()),
    }) {
        Response::Attested {
            height,
            finalized_height,
        } => {
            assert_eq!(height, 1);
            assert_eq!(finalized_height, None, "an unknown block is never finalized");
        }
        other => panic!("an attested answer was expected, got {other:?}"),
    }
}
