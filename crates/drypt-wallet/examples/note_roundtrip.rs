//! One note, end to end: seal it to a recipient, read it with a view key,
//! then derive the commitment and nullifier that spend it.
//!
//!     cargo run -p drypt-wallet --example note_roundtrip

use drypt_crypto::{Blake3Hasher, NotePlaintext};
use drypt_note::Node;
use drypt_wallet::Wallet;

fn hex(bytes: &Node) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A phrase is the whole identity: the same words always mean the same
    // address, and nothing else has to be stored.
    let alice = Wallet::from_phrase("alice's recovery phrase");
    let bob = Wallet::from_phrase("bob's recovery phrase");

    // A note is private: an amount, a nonce and the asset id. The ledger only
    // ever sees its commitment.
    let note = NotePlaintext {
        amount: 1_000,
        rho: [0x42; 32],
        asset: [0u8; 32],
    };
    let (sealed, committed) = alice.seal_output(&bob.address(), 7, &note)?;

    // Bob reads it with his view key alone: he learns the amount without
    // being able to spend it. That is exactly what a watch-only wallet is.
    let seen = bob.scan(&sealed)?.expect("the note is addressed to bob");
    println!("view key alone   amount {}", seen.amount);

    // The full open adds the spend channel: the commitment the ledger holds
    // and the nullifier that retires it.
    let spend = bob.spend(&sealed)?;
    println!("commitment       {}", hex(&spend.commitment));
    println!("nullifier        {}", hex(&spend.nullifier));
    assert_eq!(spend.commitment, committed.commitment(&Blake3Hasher));
    assert!(spend.is_for(&committed.commitment(&Blake3Hasher)));

    // Spending the same note twice derives the same nullifier: that tag is
    // what makes a double spend visible.
    assert_eq!(bob.spend(&sealed)?.nullifier, spend.nullifier);

    // A stranger learns nothing, not even that the note exists.
    let mallory = Wallet::from_phrase("mallory's recovery phrase");
    assert!(mallory.scan(&sealed)?.is_none());

    println!("ok               the round trip holds");
    Ok(())
}
