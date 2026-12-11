//! Binary Merkle commitments over already-hashed leaves, using the
//! repository's domain-separated BLAKE3.

use drypt_crypto::hash_parts;
use drypt_ledger::Node;

const DOMAIN_LEAF: &[u8] = b"drypt/research/merkle/leaf/v0";
const DOMAIN_INNER: &[u8] = b"drypt/research/merkle/inner/v0";

/// Hash one leaf value into a leaf node.
pub fn leaf(parts: &[&[u8]]) -> Node {
    hash_parts(DOMAIN_LEAF, parts)
}

fn inner(left: &Node, right: &Node) -> Node {
    hash_parts(DOMAIN_INNER, &[left, right])
}

/// A perfect binary Merkle tree. The number of leaves must be a power of two.
#[derive(Clone, Debug)]
pub struct MerkleTree {
    layers: Vec<Vec<Node>>,
}

impl MerkleTree {
    /// Builds a tree over the given leaves.
    pub fn new(leaves: Vec<Node>) -> Self {
        assert!(
            leaves.len().is_power_of_two(),
            "Merkle tree needs a power-of-two leaf count"
        );
        let mut layers = vec![leaves];
        while layers.last().expect("non-empty").len() > 1 {
            let prev = layers.last().expect("non-empty");
            layers.push(
                prev.chunks_exact(2)
                    .map(|pair| inner(&pair[0], &pair[1]))
                    .collect(),
            );
        }
        Self { layers }
    }

    pub fn root(&self) -> Node {
        self.layers.last().expect("non-empty")[0]
    }

    pub fn len(&self) -> usize {
        self.layers[0].len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Authentication path for a leaf, from the leaf level upwards.
    pub fn open(&self, index: usize) -> Vec<Node> {
        assert!(index < self.len(), "leaf index out of range");
        let mut path = Vec::with_capacity(self.layers.len() - 1);
        let mut index = index;
        for layer in &self.layers[..self.layers.len() - 1] {
            path.push(layer[index ^ 1]);
            index >>= 1;
        }
        path
    }
}

/// Checks that `leaf` is at `index` under `root`.
pub fn verify(root: Node, index: usize, leaf: Node, path: &[Node]) -> bool {
    let mut current = leaf;
    let mut index = index;
    for sibling in path {
        current = if index & 1 == 0 {
            inner(&current, sibling)
        } else {
            inner(sibling, &current)
        };
        index >>= 1;
    }
    current == root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaves(n: usize) -> Vec<Node> {
        (0..n).map(|i| leaf(&[&(i as u64).to_le_bytes()])).collect()
    }

    #[test]
    fn opens_every_leaf() {
        for n in [1, 2, 8, 64] {
            let tree = MerkleTree::new(leaves(n));
            for index in 0..n {
                let path = tree.open(index);
                assert!(verify(tree.root(), index, leaves(n)[index], &path));
            }
        }
    }

    #[test]
    fn rejects_wrong_leaf_index_or_root() {
        let tree = MerkleTree::new(leaves(8));
        let path = tree.open(3);
        let good = leaves(8)[3];
        assert!(!verify(tree.root(), 4, good, &path));
        assert!(!verify(tree.root(), 3, leaves(8)[4], &path));
        assert!(!verify([9u8; 32], 3, good, &path));
        assert!(!verify(tree.root(), 3, good, &path[..2]));
    }
}
