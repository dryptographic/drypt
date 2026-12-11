//! BLAKE3-backed hashing with strict domain separation.

use drypt_ledger::NodeHasher;
use drypt_note::NoteHasher;

use crate::Node;

/// Domain-separated BLAKE3 over length-prefixed parts.
///
/// Every part is preceded by its length, so `["ab", "c"]` and `["a", "bc"]`
/// hash differently. Domains are constant byte strings chosen by the protocol,
/// never user input.
pub fn hash_parts(domain: &[u8], parts: &[&[u8]]) -> Node {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&(domain.len() as u32).to_le_bytes());
    hasher.update(domain);
    for part in parts {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    *hasher.finalize().as_bytes()
}

/// The production hasher: BLAKE3 for the ledger tree and the note protocol.
#[derive(Clone, Copy, Debug, Default)]
pub struct Blake3Hasher;

impl NodeHasher for Blake3Hasher {
    fn empty(&self) -> Node {
        hash_parts(b"drypt/ledger/empty/v0", &[])
    }

    fn leaf(&self, payload: &[u8]) -> Node {
        hash_parts(b"drypt/ledger/leaf/v0", &[payload])
    }

    fn inner(&self, left: &Node, right: &Node) -> Node {
        hash_parts(b"drypt/ledger/node/v0", &[left, right])
    }

    fn peak_bag(&self, size: u64, peaks: &Node) -> Node {
        hash_parts(b"drypt/ledger/peaks/v0", &[&size.to_le_bytes(), peaks])
    }
}

impl NoteHasher for Blake3Hasher {
    fn hash(&self, domain: &[u8], parts: &[&[u8]]) -> Node {
        hash_parts(domain, parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_is_unambiguous() {
        assert_ne!(
            hash_parts(b"d", &[b"ab", b"c"]),
            hash_parts(b"d", &[b"a", b"bc"])
        );
    }

    #[test]
    fn domains_separate() {
        assert_ne!(hash_parts(b"a", &[b"x"]), hash_parts(b"b", &[b"x"]));
    }

    #[test]
    fn parts_order_matters() {
        assert_ne!(
            hash_parts(b"d", &[b"left", b"right"]),
            hash_parts(b"d", &[b"right", b"left"])
        );
    }
}
