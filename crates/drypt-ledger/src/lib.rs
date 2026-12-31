//! drypt-ledger: the append-only commitment ledger.
//!
//! The ledger is hash-agnostic on purpose. [`NodeHasher`] supplies every
//! cryptographic hash, so the same state machine runs under today's parameters
//! and under a future post-quantum parameter set without a rewrite (see
//! `docs/adr/0001-primitives.md`).
//!
//! State is a Merkle Mountain Range of note commitments plus a nullifier set.
//! Blocks are validated transactionally: a block either advances the ledger
//! completely or leaves it untouched.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::sync::Arc;

/// A 32-byte hash output.
pub type Node = [u8; 32];

/// The hash interface the ledger depends on.
///
/// Implementations live in `drypt-crypto`; tests in this crate use a
/// deliberately non-cryptographic mixer so the data structure is exercised on
/// its own.
pub trait NodeHasher {
    /// Root of the empty tree.
    fn empty(&self) -> Node;
    /// Hash a leaf payload.
    fn leaf(&self, payload: &[u8]) -> Node;
    /// Hash two child nodes.
    fn inner(&self, left: &Node, right: &Node) -> Node;
    /// Bind a folded peak list to the tree size.
    fn peak_bag(&self, size: u64, peaks: &Node) -> Node;
}

/// Heights of the peaks of an MMR holding `size` leaves, as stored: the set
/// bits of `size`, most significant first.
pub fn peak_heights(size: u64) -> Vec<u32> {
    let mut out = Vec::new();
    for bit in (0..64u32).rev() {
        if size & (1u64 << bit) != 0 {
            out.push(bit);
        }
    }
    out
}

/// One mountain: a perfect binary Merkle tree stored level by level.
/// `levels[0]` are leaves; the last level holds the root. Leaves are shared
/// behind an `Arc` so cloning the MMR (done per block) copies pointers, not
/// every leaf.
type Peak = Vec<Arc<Vec<Node>>>;

/// Append-only Merkle Mountain Range.
#[derive(Clone, Debug, Default)]
pub struct Mmr {
    peaks: Vec<Peak>,
    size: u64,
}

impl Mmr {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of leaves.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Append a leaf payload and return its leaf index.
    pub fn append<H: NodeHasher>(&mut self, hasher: &H, payload: &[u8]) -> u64 {
        let leaf = hasher.leaf(payload);
        self.peaks.push(vec![Arc::new(vec![leaf])]);
        while self.peaks.len() >= 2 {
            let n = self.peaks.len();
            if self.peaks[n - 2].len() != self.peaks[n - 1].len() {
                break;
            }
            let right = self.peaks.pop().expect("checked len");
            let left = self.peaks.last_mut().expect("checked len");
            // Two perfect trees of equal size merge by concatenating every
            // level, then folding the two roots into a new one: one inner
            // hash per merge, and every existing hash is reused. The merge
            // still copies the right mountain's nodes into the left's levels
            // (`extend_from_slice` below): O(2^h) node copies for a mountain
            // of height h, amortized O(log n) per append. A future
            // `Vec<Arc<[Node]>>` layout would make the copy O(h) pointers.
            let root = hasher.inner(&left.last().expect("non-empty")[0], &right.last().expect("non-empty")[0]);
            let height = right.len();
            let base = left.len();
            for (level, nodes) in right.into_iter().enumerate() {
                let target = &mut left[base - height + level];
                // Copy-on-write: a shared leaf level is copied once, here, and
                // then every later clone shares it again.
                Arc::make_mut(target).extend_from_slice(&nodes);
            }
            left.push(Arc::new(vec![root]));
        }
        self.size += 1;
        self.size - 1
    }

    /// Current root, binding every peak and the tree size.
    pub fn root<H: NodeHasher>(&self, hasher: &H) -> Node {
        let Some(last) = self.peaks.last() else {
            return hasher.empty();
        };
        let mut acc = last.last().expect("non-empty")[0];
        for peak in self.peaks.iter().rev().skip(1) {
            let p = peak.last().expect("non-empty")[0];
            acc = hasher.inner(&p, &acc);
        }
        hasher.peak_bag(self.size, &acc)
    }

    /// Inclusion proof for a leaf, if it exists.
    pub fn prove(&self, leaf_index: u64) -> Option<MmrProof> {
        if leaf_index >= self.size {
            return None;
        }
        let mut start = 0u64;
        let mut pos = 0usize;
        for (i, peak) in self.peaks.iter().enumerate() {
            let n = peak[0].len() as u64;
            if leaf_index < start + n {
                pos = i;
                break;
            }
            start += n;
        }
        let local = leaf_index - start;
        let peak = &self.peaks[pos];
        let mut siblings = Vec::with_capacity(peak.len() - 1);
        let mut idx = local as usize;
        for level in &peak[..peak.len() - 1] {
            siblings.push(level[idx ^ 1]);
            idx >>= 1;
        }
        Some(MmrProof {
            size: self.size,
            leaf_index,
            siblings,
            peaks: self
                .peaks
                .iter()
                .map(|p| p.last().expect("non-empty")[0])
                .collect(),
        })
    }
}

/// A self-contained MMR inclusion proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MmrProof {
    /// Tree size the proof was produced against.
    pub size: u64,
    /// Index of the proven leaf.
    pub leaf_index: u64,
    /// Sibling hashes from the leaf level upwards.
    pub siblings: Vec<Node>,
    /// All peak roots in stored order, the proven peak included.
    pub peaks: Vec<Node>,
}

/// Verify that `proof` shows `payload` is in the tree with root `root`.
pub fn verify<H: NodeHasher>(hasher: &H, root: Node, payload: &[u8], proof: &MmrProof) -> bool {
    if proof.size == 0 || proof.leaf_index >= proof.size {
        return false;
    }
    let heights = peak_heights(proof.size);
    if heights.len() != proof.peaks.len() {
        return false;
    }
    let mut start = 0u64;
    let mut found = None;
    for (i, &height) in heights.iter().enumerate() {
        let n = 1u64 << height;
        if proof.leaf_index < start + n {
            found = Some((i, start, height));
            break;
        }
        start += n;
    }
    let Some((pos, start, height)) = found else {
        return false;
    };
    if proof.siblings.len() != height as usize {
        return false;
    }
    let mut idx = proof.leaf_index - start;
    let mut cur = hasher.leaf(payload);
    for sibling in &proof.siblings {
        cur = if idx & 1 == 0 {
            hasher.inner(&cur, sibling)
        } else {
            hasher.inner(sibling, &cur)
        };
        idx >>= 1;
    }
    if proof.peaks[pos] != cur {
        return false;
    }
    let mut acc = *proof.peaks.last().expect("non-empty checked");
    for peak in proof.peaks.iter().rev().skip(1) {
        acc = hasher.inner(peak, &acc);
    }
    hasher.peak_bag(proof.size, &acc) == root
}

/// The chain id of the network called `name`.
///
/// Every node derives it from the same name and hasher, so a network needs no
/// registry to agree on its identity; and two networks never share one.
pub fn network_id<H: NodeHasher>(hasher: &H, name: &str) -> Node {
    hasher.inner(
        &hasher.leaf(b"drypt/ledger/chain-id/v0"),
        &hasher.leaf(name.as_bytes()),
    )
}

/// Encoded header length: height, prev hash, four roots, chain id and the
/// producer commitment.
pub const HEADER_LEN: usize = 8 + 32 * 8;

/// Block header: the ledger's entire public state commitment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub height: u64,
    pub prev: Node,
    pub notes_root: Node,
    pub nullifier_root: Node,
    /// Commitment to this block's issuance records, so a relay cannot strip or
    /// rewrite them without changing the block id.
    pub issuance_root: Node,
    /// Commitment to this block's AMM records: the pool transitions the node's
    /// AMM state applies. Opaque here for the same reason as issuance.
    pub amm_root: Node,
    /// Which network this block belongs to. Every header carries it, so two
    /// chains that start from the same empty genesis still reject each
    /// other's blocks instead of merging.
    pub chain_id: Node,
    /// Commitment to the active validator set (the fold in
    /// [`validators_root`]). The block's [`ValidatorChange`]s must reproduce
    /// it from the previous set, so no block can silently swap the set.
    pub validators_root: Node,
    /// Commitment to the producer's verifying key, or the hasher's empty
    /// node on a network that does not restrict production. The node checks it against its
    /// producer set; the ledger only commits to it.
    pub producer: Node,
}

impl Header {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN);
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.prev);
        out.extend_from_slice(&self.notes_root);
        out.extend_from_slice(&self.nullifier_root);
        out.extend_from_slice(&self.issuance_root);
        out.extend_from_slice(&self.amm_root);
        out.extend_from_slice(&self.chain_id);
        out.extend_from_slice(&self.validators_root);
        out.extend_from_slice(&self.producer);
        out
    }

    /// Block identifier.
    pub fn id<H: NodeHasher>(&self, hasher: &H) -> Node {
        hasher.leaf(&self.encode())
    }

    /// The exact bytes a producer signs: the chain id and the block id, so a
    /// seal can never be replayed on another network or another block.
    pub fn seal_message<H: NodeHasher>(&self, hasher: &H) -> Vec<u8> {
        let mut out = Vec::with_capacity(b"drypt/ledger/producer/v0".len() + 64);
        out.extend_from_slice(b"drypt/ledger/producer/v0");
        out.extend_from_slice(&self.chain_id);
        out.extend_from_slice(&self.id(hasher));
        out
    }
}

/// A block: a header plus the notes, nullifiers and issuance records it
/// introduces.
///
/// A mint record is opaque here: the ledger commits to it and the node's
/// issuance rule (`drypt-asset`) interprets it. Keeping it opaque means the
/// ledger stays a pure commitment machine and its codec has no policy in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub header: Header,
    pub notes: Vec<Node>,
    pub nullifiers: Vec<Node>,
    /// Encoded mint authorisations, opaque to the ledger.
    pub mints: Vec<Vec<u8>>,
    /// Encoded issuer renunciations, opaque to the ledger.
    pub renounces: Vec<Vec<u8>>,
    /// Encoded AMM records: pool transitions, opaque to the ledger and
    /// interpreted by the node's AMM state.
    pub amm: Vec<Vec<u8>>,
    /// Changes to the validator set this block declares; the header commits
    /// to the set they produce.
    pub validator_changes: Vec<ValidatorChange>,
    /// The producer's ML-DSA-65 verifying key, empty when unrestricted. The
    /// header commits only to its hash, so the key can be checked against it.
    pub producer_key: Vec<u8>,
    /// The producer's signature over [`Header::seal_message`], empty when
    /// unrestricted.
    pub seal: Vec<u8>,
}

/// Why a byte slice is not a canonical block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodecError {
    /// The input ended before the block did.
    Truncated,
    /// The input continued after the block ended.
    TrailingData,
    /// A field is not what its encoding must be.
    Malformed,
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "block encoding ended early"),
            Self::TrailingData => write!(f, "block encoding has trailing bytes"),
            Self::Malformed => write!(f, "block encoding has a malformed field"),
        }
    }
}

impl std::error::Error for CodecError {}

struct Cursor<'a> {
    raw: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(raw: &'a [u8]) -> Self {
        Self { raw, offset: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], CodecError> {
        let end = self.offset.checked_add(n).ok_or(CodecError::Truncated)?;
        let slice = self
            .raw
            .get(self.offset..end)
            .ok_or(CodecError::Truncated)?;
        self.offset = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, CodecError> {
        let bytes = self.take(4)?;
        let mut out = [0u8; 4];
        out.copy_from_slice(bytes);
        Ok(u32::from_le_bytes(out))
    }

    fn u64(&mut self) -> Result<u64, CodecError> {
        let bytes = self.take(8)?;
        let mut out = [0u8; 8];
        out.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(out))
    }

    fn node(&mut self) -> Result<Node, CodecError> {
        let bytes = self.take(32)?;
        let mut out = [0u8; 32];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    fn nodes(&mut self) -> Result<Vec<Node>, CodecError> {
        let count = self.u32()? as usize;
        // Hostile input must not drive a huge allocation: grow as needed.
        let mut out = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            out.push(self.node()?);
        }
        Ok(out)
    }

    fn records(&mut self) -> Result<Vec<Vec<u8>>, CodecError> {
        let count = self.u32()? as usize;
        // Same discipline as `nodes`: a length prefix is never trusted.
        let mut out = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            let len = self.u32()? as usize;
            out.push(self.take(len)?.to_vec());
        }
        Ok(out)
    }

    fn blob(&mut self) -> Result<Vec<u8>, CodecError> {
        let len = self.u32()? as usize;
        Ok(self.take(len)?.to_vec())
    }

    fn is_empty(&self) -> bool {
        self.offset == self.raw.len()
    }
}

impl Block {
    /// Canonical wire encoding: header, then length-prefixed notes, nullifiers
    /// and issuance records.
    #[allow(clippy::expect_used)] // 4 billion entries cannot fit in memory.
    pub fn encode(&self) -> Vec<u8> {
        let notes: u32 = self.notes.len().try_into().expect("note count fits u32");
        let nullifiers: u32 = self
            .nullifiers
            .len()
            .try_into()
            .expect("nullifier count fits u32");
        let mints: u32 = self.mints.len().try_into().expect("mint count fits u32");
        let renounces: u32 = self
            .renounces
            .len()
            .try_into()
            .expect("renounce count fits u32");
        let mut out = Vec::with_capacity(
            8 + 32 * 4
                + 8
                + 32 * (self.notes.len() + self.nullifiers.len())
                + 4
                + self.mints.iter().map(|m| 4 + m.len()).sum::<usize>()
                + 4
                + self.renounces.iter().map(|r| 4 + r.len()).sum::<usize>()
                + 4
                + self.amm.iter().map(|a| 4 + a.len()).sum::<usize>(),
        );
        out.extend_from_slice(&self.header.encode());
        out.extend_from_slice(&notes.to_le_bytes());
        for note in &self.notes {
            out.extend_from_slice(note);
        }
        out.extend_from_slice(&nullifiers.to_le_bytes());
        for nullifier in &self.nullifiers {
            out.extend_from_slice(nullifier);
        }
        out.extend_from_slice(&mints.to_le_bytes());
        for mint in &self.mints {
            let len: u32 = mint.len().try_into().expect("mint record fits u32");
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(mint);
        }
        out.extend_from_slice(&renounces.to_le_bytes());
        for renounce in &self.renounces {
            let len: u32 = renounce.len().try_into().expect("renounce record fits u32");
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(renounce);
        }
        let amm: u32 = self.amm.len().try_into().expect("amm record count fits u32");
        out.extend_from_slice(&amm.to_le_bytes());
        for record in &self.amm {
            let len: u32 = record.len().try_into().expect("amm record fits u32");
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(record);
        }
        let changes: u32 = self
            .validator_changes
            .len()
            .try_into()
            .expect("validator change count fits u32");
        out.extend_from_slice(&changes.to_le_bytes());
        for change in &self.validator_changes {
            out.extend_from_slice(&change.encode());
        }
        for field in [&self.producer_key, &self.seal] {
            let len: u32 = field.len().try_into().expect("seal field fits u32");
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(field);
        }
        out
    }

    /// Decode the canonical wire encoding, rejecting anything non-canonical.
    pub fn decode(raw: &[u8]) -> Result<Self, CodecError> {
        let mut cursor = Cursor::new(raw);
        let height = cursor.u64()?;
        let prev = cursor.node()?;
        let notes_root = cursor.node()?;
        let nullifier_root = cursor.node()?;
        let issuance_root = cursor.node()?;
        let amm_root = cursor.node()?;
        let chain_id = cursor.node()?;
        let validators_root = cursor.node()?;
        let producer = cursor.node()?;
        let notes = cursor.nodes()?;
        let nullifiers = cursor.nodes()?;
        let mints = cursor.records()?;
        let renounces = cursor.records()?;
        let amm = cursor.records()?;
        let change_count = cursor.u32()?;
        let mut validator_changes = Vec::with_capacity((change_count as usize).min(1024));
        for _ in 0..change_count {
            validator_changes.push(ValidatorChange::decode(&mut cursor)?);
        }
        let producer_key = cursor.blob()?;
        let seal = cursor.blob()?;
        if !cursor.is_empty() {
            return Err(CodecError::TrailingData);
        }
        Ok(Self {
            header: Header {
                height,
                prev,
                notes_root,
                nullifier_root,
                issuance_root,
                amm_root,
                chain_id,
                validators_root,
                producer,
            },
            notes,
            nullifiers,
            mints,
            renounces,
            amm,
            validator_changes,
            producer_key,
            seal,
        })
    }
}

#[cfg(test)]
mod codec_tests {
    use super::*;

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

    #[test]
    fn block_codec_round_trips() {
        let block = sample();
        assert_eq!(Block::decode(&block.encode()).expect("decode"), block);
    }

    #[test]
    fn empty_block_round_trips() {
        let block = Block {
            header: Header {
                height: 0,
                prev: [0u8; 32],
                notes_root: [0u8; 32],
                nullifier_root: [0u8; 32],
                issuance_root: [0u8; 32],
                amm_root: [0u8; 32],
                chain_id: [9u8; 32],
                validators_root: [0u8; 32],
                producer: [0u8; 32],
            },
            notes: Vec::new(),
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
            validator_changes: Vec::new(),
            producer_key: Vec::new(),
            seal: Vec::new(),
        };
        assert_eq!(Block::decode(&block.encode()).expect("decode"), block);
    }

    #[test]
    fn block_codec_rejects_truncated_and_trailing_input() {
        let raw = sample().encode();
        for cut in 0..raw.len() {
            assert_eq!(Block::decode(&raw[..cut]), Err(CodecError::Truncated));
        }
        let mut longer = raw;
        longer.push(0);
        assert_eq!(Block::decode(&longer), Err(CodecError::TrailingData));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LedgerError {
    Height { expected: u64, found: u64 },
    Prev { expected: Node, found: Node },
    DoubleSpend(Node),
    NotesRoot { expected: Node, found: Node },
    NullifierRoot { expected: Node, found: Node },
    IssuanceRoot { expected: Node, found: Node },
    /// The header's AMM commitment is not the one its records produce.
    AmmRoot { expected: Node, found: Node },
    /// The block was produced on another network.
    Chain { expected: Node, found: Node },
    /// The header's validator commitment is not the one its changes produce.
    ValidatorsRoot { expected: Node, found: Node },
    /// A block adds a validator that is already active.
    ValidatorExists(Node),
    /// A block removes a validator that is not active.
    ValidatorUnknown(Node),
    /// A block removed every validator: an empty set disables the producer
    /// check, so a chain may never be emptied by a block.
    ValidatorSetEmpty,
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Height { expected, found } => {
                write!(f, "block height {found} does not follow {expected}")
            }
            Self::Prev { expected, found } => {
                write!(
                    f,
                    "prev hash {} does not match tip {}",
                    hex32(found),
                    hex32(expected)
                )
            }
            Self::DoubleSpend(n) => write!(f, "nullifier {} already spent", hex32(n)),
            Self::NotesRoot { expected, found } => {
                write!(
                    f,
                    "notes root {} does not match {}",
                    hex32(found),
                    hex32(expected)
                )
            }
            Self::NullifierRoot { expected, found } => {
                write!(
                    f,
                    "nullifier root {} does not match {}",
                    hex32(found),
                    hex32(expected)
                )
            }
            Self::Chain { expected, found } => {
                write!(
                    f,
                    "block chain id {} does not match this network's {}",
                    hex32(found),
                    hex32(expected)
                )
            }
            Self::IssuanceRoot { expected, found } => {
                write!(
                    f,
                    "issuance root {} does not match {}",
                    hex32(found),
                    hex32(expected)
                )
            }
            Self::AmmRoot { expected, found } => {
                write!(
                    f,
                    "amm root {} does not match {}",
                    hex32(found),
                    hex32(expected)
                )
            }
            Self::ValidatorsRoot { expected, found } => {
                write!(
                    f,
                    "validator root {} does not match {}",
                    hex32(found),
                    hex32(expected)
                )
            }
            Self::ValidatorExists(n) => {
                write!(f, "validator {} is already active", hex32(n))
            }
            Self::ValidatorUnknown(n) => {
                write!(f, "validator {} is not active", hex32(n))
            }
            Self::ValidatorSetEmpty => write!(f, "the block removes the last validator"),
        }
    }
}

impl std::error::Error for LedgerError {}

fn hex32(node: &Node) -> String {
    node.iter().map(|b| format!("{b:02x}")).collect()
}

fn fold_nullifiers<H: NodeHasher>(hasher: &H, spent: &BTreeSet<Node>) -> Node {
    let mut acc = hasher.empty();
    for n in spent {
        acc = hasher.inner(&acc, n);
    }
    acc
}

/// Refuses a nullifier that is already spent or repeated within one block.
///
/// The spent set keeps one copy of each nullifier, so a block that names one
/// twice would fold it once and its header could never match the set.
fn check_nullifiers(spent: &BTreeSet<Node>, nullifiers: &[Node]) -> Result<(), LedgerError> {
    let mut seen = BTreeSet::new();
    for n in nullifiers {
        if spent.contains(n) || !seen.insert(*n) {
            return Err(LedgerError::DoubleSpend(*n));
        }
    }
    Ok(())
}

/// The nullifier root `spent` would have after inserting `extra`, folded in
/// sorted order without cloning the set.
fn fold_nullifiers_with<H: NodeHasher>(hasher: &H, spent: &BTreeSet<Node>, extra: &[Node]) -> Node {
    let mut sorted: Vec<&Node> = extra.iter().collect();
    sorted.sort_unstable();
    let mut extras = sorted.into_iter().peekable();
    let mut base = spent.iter();
    let mut next = base.next();
    let mut acc = hasher.empty();
    loop {
        let take_extra = match (next, extras.peek()) {
            (Some(b), Some(e)) => e <= &b,
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (None, None) => break,
        };
        let node = if take_extra {
            *extras.next().expect("peeked")
        } else {
            let node = *next.expect("checked");
            next = base.next();
            node
        };
        acc = hasher.inner(&acc, &node);
    }
    acc
}

/// Commits to both issuance lists: a relay cannot move a record between
/// them, or reorder them, without changing the header.
fn issuance_root<H: NodeHasher>(hasher: &H, mints: &[Vec<u8>], renounces: &[Vec<u8>]) -> Node {
    let mints = fold_records(hasher, mints);
    let renounces = fold_records(hasher, renounces);
    hasher.inner(
        &hasher.leaf(b"drypt/ledger/issuance/v0"),
        &hasher.inner(&mints, &renounces),
    )
}

/// Commits to a block's AMM records, in block order. Domain-separated from
/// issuance so a record cannot move between the two sections.
fn amm_root<H: NodeHasher>(hasher: &H, records: &[Vec<u8>]) -> Node {
    hasher.inner(
        &hasher.leaf(b"drypt/ledger/amm/v0"),
        &fold_records(hasher, records),
    )
}

/// Folds issuance records into the header commitment, in block order.
fn fold_records<H: NodeHasher>(hasher: &H, records: &[Vec<u8>]) -> Node {
    let mut acc = hasher.empty();
    for record in records {
        acc = hasher.inner(&acc, &hasher.leaf(record));
    }
    acc
}

/// Domain for a validator's key commitment, which the header carries.
///
/// Fixed here rather than taken from [`NodeHasher`]: a validator's identity
/// must not change when the ledger's pluggable hash does, or a parameter
/// upgrade would silently re-identify every validator (ADR 0021).
pub const DOMAIN_VALIDATOR: &[u8] = b"drypt/consensus/producer/v0";

/// The commitment a header carries for a validator's verifying key.
///
/// A function of the ledger's own [`NodeHasher`], so the state machine stays
/// hash-agnostic and no dependency on a concrete hash enters here.
pub fn validator_commitment<H: NodeHasher>(hasher: &H, verifying_key: &[u8]) -> Node {
    hasher.inner(&hasher.leaf(DOMAIN_VALIDATOR), &hasher.leaf(verifying_key))
}

/// One change to the validator set a block declares.
///
/// A validator joins by its verifying key: the commitment is derived from it,
/// so the chain alone is enough for a node to verify that validator's
/// attestations (ADR 0021). A removal names a commitment already on chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidatorChange {
    Add(Vec<u8>),
    Remove(Node),
}

impl ValidatorChange {
    fn tag(&self) -> u8 {
        match self {
            Self::Add(_) => 0,
            Self::Remove(_) => 1,
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = vec![self.tag()];
        match self {
            Self::Add(key) => {
                let len: u32 = key.len().try_into().expect("a verifying key fits u32");
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(key);
            }
            Self::Remove(node) => out.extend_from_slice(node),
        }
        out
    }

    fn decode(cursor: &mut Cursor<'_>) -> Result<Self, CodecError> {
        let tag = cursor.take(1)?[0];
        match tag {
            0 => {
                let len = cursor.u32()? as usize;
                Ok(Self::Add(cursor.take(len)?.to_vec()))
            }
            1 => Ok(Self::Remove(cursor.node()?)),
            _ => Err(CodecError::Malformed),
        }
    }
}

/// The commitment to a validator set: a domain leaf folded over the sorted
/// key commitments, so the header binds the exact set and nothing else.
pub fn validators_root<H: NodeHasher>(hasher: &H, validators: &BTreeSet<Node>) -> Node {
    let mut acc = hasher.empty();
    for validator in validators {
        acc = hasher.inner(&acc, validator);
    }
    hasher.inner(&hasher.leaf(b"drypt/ledger/validators/v0"), &acc)
}

/// What a block's validator changes produce.
struct AppliedChanges {
    /// The committed set after the changes.
    validators: BTreeSet<Node>,
    /// The verifying keys new members bring, by commitment.
    keys: Vec<(Node, Vec<u8>)>,
}

/// Applies validator changes to a set, refusing anything ambiguous: adding a
/// member twice, or removing one that is not there. Also returns the
/// verifying keys the added members bring, which the ledger keeps so it can
/// hand out the active set as keys.
fn apply_changes<H: NodeHasher>(
    hasher: &H,
    validators: &BTreeSet<Node>,
    changes: &[ValidatorChange],
) -> Result<AppliedChanges, LedgerError> {
    let mut next = validators.clone();
    let mut added = Vec::new();
    for change in changes {
        match change {
            ValidatorChange::Add(key) => {
                let node = validator_commitment(hasher, key);
                if !next.insert(node) {
                    return Err(LedgerError::ValidatorExists(node));
                }
                added.push((node, key.clone()));
            }
            ValidatorChange::Remove(node) => {
                if !next.remove(node) {
                    return Err(LedgerError::ValidatorUnknown(*node));
                }
            }
        }
    }
    // An empty set means "no producer authority" downstream, which the node
    // reads as an open network: a block may never empty a set that had members.
    if next.is_empty() && !validators.is_empty() {
        return Err(LedgerError::ValidatorSetEmpty);
    }
    Ok(AppliedChanges {
        validators: next,
        keys: added,
    })
}

/// Blocks a validator change waits before it decides authority.
///
/// Long enough that the declaring block is normally finalized first. The
/// effective set is a function of the block log alone, so replay never
/// depends on finality state (ADR 0020).
pub const VALIDATOR_DELAY: u64 = 64;

/// The chain state machine.
#[derive(Clone, Debug)]
pub struct Ledger<H: NodeHasher> {
    hasher: H,
    mmr: Mmr,
    spent: BTreeSet<Node>,
    header: Header,
    /// The committed validator set, as key commitments. Rebuilt from the
    /// block log: the header commits to it and every change is in a block.
    validators: BTreeSet<Node>,
    /// The verifying key behind each commitment, learned from the `Add`
    /// changes on chain and rebuilt by replay, so a node that has the blocks
    /// verifies attestations with no configuration (ADR 0021).
    keys: BTreeMap<Node, Vec<u8>>,
    /// The committed set after each of the last [`VALIDATOR_DELAY`] blocks,
    /// oldest first: its front decides authority at the next block.
    window: VecDeque<BTreeSet<Node>>,
    /// The set at height 0, from the genesis ceremony: what authority is
    /// while the window fills.
    genesis: BTreeSet<Node>,
    /// Nullifier root computed lazily for the current spent set, and kept
    /// exact after every applied block: `apply` validates the block's root
    /// against the fold it already computed and stores that value here, so the
    /// next read is O(1) instead of folding the whole set again.
    nullifiers: std::cell::OnceCell<Node>,
}

impl<H: NodeHasher> Ledger<H> {
    /// Fresh chain at height 0 on the devnet's chain id.
    pub fn new(hasher: H) -> Self {
        let chain_id = network_id(&hasher, "devnet");
        Self::with_chain(hasher, chain_id)
    }

    /// Fresh chain at height 0 on the network `chain_id` names.
    pub fn with_chain(hasher: H, chain_id: Node) -> Self {
        Self::with_genesis(hasher, chain_id, BTreeSet::new())
    }

    /// Fresh chain at height 0 on `chain_id` whose genesis set is
    /// `validators`: the ceremony publishes who may produce from block 1.
    pub fn with_genesis(hasher: H, chain_id: Node, validators: BTreeSet<Node>) -> Self {
        let header = Header {
            height: 0,
            prev: hasher.empty(),
            notes_root: hasher.empty(),
            nullifier_root: hasher.empty(),
            issuance_root: hasher.empty(),
            amm_root: amm_root(&hasher, &[]),
            chain_id,
            validators_root: validators_root(&hasher, &validators),
            producer: hasher.empty(),
        };
        Self {
            hasher,
            mmr: Mmr::new(),
            spent: BTreeSet::new(),
            header,
            validators: validators.clone(),
            keys: BTreeMap::new(),
            window: VecDeque::new(),
            genesis: validators,
            nullifiers: std::cell::OnceCell::new(),
        }
    }

    /// The set that decides authority at the next block: the committed set
    /// [`VALIDATOR_DELAY`] blocks back, or the genesis set while the window
    /// fills. A change is committed at once and effective only here.
    pub fn active_validators(&self) -> &BTreeSet<Node> {
        if self.window.len() < VALIDATOR_DELAY as usize {
            &self.genesis
        } else {
            self.window.front().expect("a full window")
        }
    }

    /// The verifying keys of the set that decides authority at the next
    /// block, or `None` when the chain names a validator whose key this
    /// ledger never learned.
    pub fn active_validator_keys(&self) -> Option<Vec<Vec<u8>>> {
        self.active_validators()
            .iter()
            .map(|node| self.keys.get(node).cloned())
            .collect()
    }

    /// The verifying key behind a commitment, once the chain declared it.
    pub fn validator_key(&self, commitment: &Node) -> Option<&[u8]> {
        self.keys.get(commitment).map(Vec::as_slice)
    }

    /// The set at height 0, as key commitments.
    pub fn genesis_validators(&self) -> &BTreeSet<Node> {
        &self.genesis
    }

    /// The verifying keys of the set at height 0, or `None` when one is not
    /// on chain. Empty before the first block.
    pub fn genesis_keys(&self) -> Option<Vec<Vec<u8>>> {
        self.genesis
            .iter()
            .map(|node| self.keys.get(node).cloned())
            .collect()
    }

    /// The chain id this ledger accepts blocks for.
    pub fn chain_id(&self) -> Node {
        self.header.chain_id
    }

    pub fn hasher(&self) -> &H {
        &self.hasher
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Identifier of the current tip.
    pub fn tip(&self) -> Node {
        self.header.id(&self.hasher)
    }

    pub fn notes_root(&self) -> Node {
        self.mmr.root(&self.hasher)
    }

    pub fn nullifier_root(&self) -> Node {
        *self
            .nullifiers
            .get_or_init(|| fold_nullifiers(&self.hasher, &self.spent))
    }

    pub fn note_count(&self) -> u64 {
        self.mmr.size()
    }

    pub fn is_spent(&self, nullifier: &Node) -> bool {
        self.spent.contains(nullifier)
    }

    /// The active validator set, as key commitments.
    pub fn validators(&self) -> &BTreeSet<Node> {
        &self.validators
    }

    /// Inclusion proof for the note commitment at `index`.
    pub fn prove_note(&self, index: u64) -> Option<MmrProof> {
        self.mmr.prove(index)
    }

    /// Build the next block for the given notes, nullifiers and issuance
    /// records.
    pub fn draft(
        &self,
        notes: Vec<Node>,
        nullifiers: Vec<Node>,
        mints: Vec<Vec<u8>>,
        renounces: Vec<Vec<u8>>,
    ) -> Result<Block, LedgerError> {
        self.draft_with(notes, nullifiers, mints, renounces, Vec::new(), Vec::new())
    }

    /// Like [`Self::draft`], and the block also carries AMM records and
    /// declares validator changes.
    pub fn draft_with(
        &self,
        notes: Vec<Node>,
        nullifiers: Vec<Node>,
        mints: Vec<Vec<u8>>,
        renounces: Vec<Vec<u8>>,
        amm: Vec<Vec<u8>>,
        validator_changes: Vec<ValidatorChange>,
    ) -> Result<Block, LedgerError> {
        let validators =
            apply_changes(&self.hasher, &self.validators, &validator_changes)?.validators;
        check_nullifiers(&self.spent, &nullifiers)?;
        let mut mmr = self.mmr.clone();
        for c in &notes {
            mmr.append(&self.hasher, c);
        }
        Ok(Block {
            header: Header {
                height: self.header.height + 1,
                prev: self.tip(),
                notes_root: mmr.root(&self.hasher),
                // No nullifiers means the current root: read the cached one
                // rather than folding the whole spent set on every draft.
                nullifier_root: if nullifiers.is_empty() {
                    self.nullifier_root()
                } else {
                    fold_nullifiers_with(&self.hasher, &self.spent, &nullifiers)
                },
                issuance_root: issuance_root(&self.hasher, &mints, &renounces),
                amm_root: amm_root(&self.hasher, &amm),
                chain_id: self.header.chain_id,
                validators_root: validators_root(&self.hasher, &validators),
                // The producer seals the block after it is assembled: the seal
                // signs the id, which only exists once the header does.
                producer: self.hasher.empty(),
            },
            notes,
            nullifiers,
            mints,
            renounces,
            amm,
            validator_changes,
            producer_key: Vec::new(),
            seal: Vec::new(),
        })
    }

    /// Validate and apply a block.
    pub fn apply(&mut self, block: &Block) -> Result<(), LedgerError> {
        if block.header.chain_id != self.header.chain_id {
            return Err(LedgerError::Chain {
                expected: self.header.chain_id,
                found: block.header.chain_id,
            });
        }
        let expected = self.header.height + 1;
        if block.header.height != expected {
            return Err(LedgerError::Height {
                expected,
                found: block.header.height,
            });
        }
        let tip = self.tip();
        if block.header.prev != tip {
            return Err(LedgerError::Prev {
                expected: tip,
                found: block.header.prev,
            });
        }
        // Check against the unchanged state first, and only then commit.
        // Cloning the whole spent set before validating made every block
        // O(state), so chain replay was quadratic in its length; the spent set
        // is never cloned here, and the MMR clone below only shares its peaks
        // until a note forces a copy of the merged level.
        check_nullifiers(&self.spent, &block.nullifiers)?;
        // Build the post-block MMR once: its root validates the header and the
        // same tree is committed in place below instead of appending twice.
        let next_mmr = if block.notes.is_empty() {
            None
        } else {
            let mut mmr = self.mmr.clone();
            for c in &block.notes {
                mmr.append(&self.hasher, c);
            }
            Some(mmr)
        };
        let notes_root = match &next_mmr {
            Some(mmr) => mmr.root(&self.hasher),
            None => self.notes_root(),
        };
        if block.header.notes_root != notes_root {
            return Err(LedgerError::NotesRoot {
                expected: notes_root,
                found: block.header.notes_root,
            });
        }
        // Folding the whole spent set is O(spent); a block with no nullifiers
        // already has its root cached, so read it instead of folding again.
        let nullifier_root = if block.nullifiers.is_empty() {
            self.nullifier_root()
        } else {
            fold_nullifiers_with(&self.hasher, &self.spent, &block.nullifiers)
        };
        if block.header.nullifier_root != nullifier_root {
            return Err(LedgerError::NullifierRoot {
                expected: nullifier_root,
                found: block.header.nullifier_root,
            });
        }
        let expected_issuance =
            issuance_root(&self.hasher, &block.mints, &block.renounces);
        if block.header.issuance_root != expected_issuance {
            return Err(LedgerError::IssuanceRoot {
                expected: expected_issuance,
                found: block.header.issuance_root,
            });
        }
        let expected_amm = amm_root(&self.hasher, &block.amm);
        if block.header.amm_root != expected_amm {
            return Err(LedgerError::AmmRoot {
                expected: expected_amm,
                found: block.header.amm_root,
            });
        }
        let applied =
            apply_changes(&self.hasher, &self.validators, &block.validator_changes)?;
        let expected_validators = validators_root(&self.hasher, &applied.validators);
        if block.header.validators_root != expected_validators {
            return Err(LedgerError::ValidatorsRoot {
                expected: expected_validators,
                found: block.header.validators_root,
            });
        }
        // Every check passed: commit in place.
        if let Some(mmr) = next_mmr {
            self.mmr = mmr;
        }
        for n in &block.nullifiers {
            self.spent.insert(*n);
        }
        // The root validated above was folded over `spent` plus this block's
        // nullifiers, which is now exactly `spent`: keep it instead of
        // dropping the cache and re-folding on the next read.
        self.nullifiers = std::cell::OnceCell::from(nullifier_root);
        self.commit_validators(applied, &block.validator_changes);
        self.header = block.header.clone();
        Ok(())
    }

    /// Advances the validator bookkeeping by one block's changes, leaving the
    /// note tree and spent set untouched.
    ///
    /// This is exactly the state [`Self::active_validators`] depends on: a
    /// caller replaying a chain's validator history (to check each block's
    /// producer against the set of its own height) does not pay for the MMR or
    /// the nullifier fold. It does not check a block header; pass only changes
    /// that already came from a validated block.
    pub fn apply_validators(&mut self, changes: &[ValidatorChange]) -> Result<(), LedgerError> {
        let applied = apply_changes(&self.hasher, &self.validators, changes)?;
        self.commit_validators(applied, changes);
        Ok(())
    }

    /// Commits a validated set of validator changes: the set, its keys, the
    /// genesis base and the sliding authority window.
    fn commit_validators(&mut self, applied: AppliedChanges, changes: &[ValidatorChange]) {
        self.validators = applied.validators;
        for (node, key) in applied.keys {
            self.keys.insert(node, key);
        }
        for change in changes {
            if let ValidatorChange::Remove(node) = change {
                // A block may remove and re-add the same commitment: the key
                // the re-add declared must survive the earlier removal.
                if !self.validators.contains(node) {
                    self.keys.remove(node);
                }
            }
        }
        // The genesis block establishes the base authority immediately:
        // there is no earlier set to protect, so the delay starts after it.
        if self.window.is_empty() {
            self.genesis = self.validators.clone();
        }
        // The authority window slides one block: what was committed
        // VALIDATOR_DELAY blocks ago decides at the next block.
        self.window.push_back(self.validators.clone());
        if self.window.len() > VALIDATOR_DELAY as usize {
            self.window.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Non-cryptographic mixer. Structure tests only.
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

    impl NodeHasher for TestHasher {
        fn empty(&self) -> Node {
            [0u8; 32]
        }
        fn leaf(&self, payload: &[u8]) -> Node {
            mix(b"leaf", &[payload])
        }
        fn inner(&self, left: &Node, right: &Node) -> Node {
            mix(b"node", &[left, right])
        }
        fn peak_bag(&self, size: u64, peaks: &Node) -> Node {
            mix(b"bag", &[&size.to_le_bytes(), peaks])
        }
    }

    /// A verifying key for tests: any bytes are a key.
    fn key(byte: u8) -> Vec<u8> {
        vec![byte; 32]
    }

    /// The commitment `key(byte)` produces.
    fn committed(byte: u8) -> Node {
        validator_commitment(&TestHasher, &key(byte))
    }

    #[test]
    fn peak_heights_match_set_bits() {
        assert_eq!(peak_heights(0), Vec::<u32>::new());
        assert_eq!(peak_heights(1), vec![0]);
        assert_eq!(peak_heights(3), vec![1, 0]);
        assert_eq!(peak_heights(5), vec![2, 0]);
        assert_eq!(peak_heights(37), vec![5, 2, 0]);
    }

    #[test]
    fn every_leaf_proves_for_many_sizes() {
        let hasher = TestHasher;
        for size in 1..=37u64 {
            let mut mmr = Mmr::new();
            for i in 0..size {
                mmr.append(&hasher, &i.to_le_bytes());
            }
            let root = mmr.root(&hasher);
            for i in 0..size {
                let proof = mmr.prove(i).expect("leaf exists");
                assert!(
                    verify(&hasher, root, &i.to_le_bytes(), &proof),
                    "size {size} leaf {i}"
                );
            }
        }
    }

    /// The incremental merge must agree with a mountain rebuilt from the
    /// leaves at every size, including every merge boundary.
    #[test]
    fn append_matches_a_full_rebuild_for_many_sizes() {
        let hasher = TestHasher;
        let mut mmr = Mmr::new();
        let mut leaves: Vec<Node> = Vec::new();
        for i in 0..70u64 {
            mmr.append(&hasher, &i.to_le_bytes());
            leaves.push(hasher.leaf(&i.to_le_bytes()));

            // Peaks are the perfect mountains named by the binary digits of
            // the size, highest bit first; leaves are laid out smallest first.
            let size = i + 1;
            let mut peaks: Vec<Node> = Vec::new();
            let mut offset = 0usize;
            for bit in (0..64u32).rev().filter(|b| size & (1u64 << b) != 0) {
                let n = 1usize << bit;
                let mut level: Vec<Node> = leaves[offset..offset + n].to_vec();
                while level.len() > 1 {
                    level = level
                        .chunks_exact(2)
                        .map(|pair| hasher.inner(&pair[0], &pair[1]))
                        .collect();
                }
                peaks.push(level[0]);
                offset += n;
            }
            // Mirror `Mmr::root`: start at the smallest peak and fold each
            // larger one in front of the accumulator.
            let mut acc = *peaks.last().expect("non-empty");
            for peak in peaks[..peaks.len() - 1].iter().rev() {
                acc = hasher.inner(peak, &acc);
            }
            let expected = hasher.peak_bag(i + 1, &acc);
            assert_eq!(mmr.root(&hasher), expected, "size {}", i + 1);
        }
    }

    #[test]
    fn the_cached_nullifier_root_matches_a_fresh_fold_after_every_block() {
        let mut ledger = Ledger::new(TestHasher);
        for round in 1u8..=6 {
            let block = ledger
                .draft(vec![], vec![[round; 32], [round + 100; 32]], vec![], vec![])
                .expect("draft");
            ledger.apply(&block).expect("apply");
            assert_eq!(
                ledger.nullifier_root(),
                fold_nullifiers(ledger.hasher(), &ledger.spent),
                "round {round}"
            );
            assert_eq!(ledger.header().nullifier_root, ledger.nullifier_root());
        }
        // A draft with no nullifiers reads the cache and still matches.
        let empty = ledger.draft(vec![[1u8; 32]], vec![], vec![], vec![]).expect("draft");
        assert_eq!(empty.header.nullifier_root, ledger.nullifier_root());
    }

    #[test]
    fn a_nullifier_repeated_in_one_block_is_refused() {
        let mut ledger = Ledger::new(TestHasher);
        let mut block = ledger
            .draft(vec![], vec![[9u8; 32]], vec![], vec![])
            .expect("draft");
        block.nullifiers.push([9u8; 32]);
        block.header.nullifier_root = fold_nullifiers_with(&TestHasher, &ledger.spent, &block.nullifiers);
        assert_eq!(
            ledger.apply(&block),
            Err(LedgerError::DoubleSpend([9u8; 32]))
        );
        assert!(!ledger.is_spent(&[9u8; 32]), "nothing was applied");
        assert_eq!(ledger.header().height, 0);
        assert_eq!(ledger.nullifier_root(), fold_nullifiers(&TestHasher, &ledger.spent));
    }

    #[test]
    fn proof_rejects_wrong_payload_and_root() {
        let hasher = TestHasher;
        let mut mmr = Mmr::new();
        for i in 0..9u64 {
            mmr.append(&hasher, &i.to_le_bytes());
        }
        let root = mmr.root(&hasher);
        let proof = mmr.prove(4).expect("leaf exists");
        assert!(!verify(&hasher, root, &99u64.to_le_bytes(), &proof));
        assert!(!verify(&hasher, [7u8; 32], &4u64.to_le_bytes(), &proof));
    }

    #[test]
    fn root_changes_on_append() {
        let hasher = TestHasher;
        let mut mmr = Mmr::new();
        let empty = mmr.root(&hasher);
        mmr.append(&hasher, b"a");
        let one = mmr.root(&hasher);
        mmr.append(&hasher, b"b");
        let two = mmr.root(&hasher);
        assert_ne!(empty, one);
        assert_ne!(one, two);
    }

    #[test]
    fn a_block_from_another_network_is_rejected() {
        let mut ledger = Ledger::new(TestHasher);
        let other = Ledger::with_chain(TestHasher, [7u8; 32]);
        assert_ne!(ledger.chain_id(), other.chain_id());
        let block = other.draft(vec![], vec![], vec![], vec![]).expect("draft");
        assert!(matches!(
            ledger.apply(&block),
            Err(LedgerError::Chain { .. })
        ));
        assert_eq!(ledger.header().height, 0, "nothing was applied");
    }

    #[test]
    fn blocks_advance_and_reject_tampering() {
        let hasher = TestHasher;
        let mut ledger = Ledger::new(hasher);
        let block = ledger
            .draft(vec![[1u8; 32], [2u8; 32]], vec![[9u8; 32]], vec![vec![1, 2, 3]], vec![])
            .expect("valid draft");
        ledger.apply(&block).expect("valid block");
        assert_eq!(ledger.note_count(), 2);
        assert!(ledger.is_spent(&[9u8; 32]));

        let err = ledger
            .draft(vec![[3u8; 32]], vec![[9u8; 32]], vec![], vec![])
            .expect_err("double spend");
        assert_eq!(err, LedgerError::DoubleSpend([9u8; 32]));

        let mut bad = ledger
            .draft(vec![[4u8; 32]], vec![], vec![], vec![])
            .expect("valid draft");
        bad.header.notes_root = [0u8; 32];
        assert!(matches!(
            ledger.apply(&bad),
            Err(LedgerError::NotesRoot { .. })
        ));

        // An issuance record that the header does not commit to is rejected.
        let mut stripped = ledger
            .draft(vec![], vec![], vec![vec![7, 7]], vec![])
            .expect("valid draft");
        stripped.mints.clear();
        assert!(matches!(
            ledger.apply(&stripped),
            Err(LedgerError::IssuanceRoot { .. })
        ));

        // An AMM record that the header does not commit to is rejected.
        let mut stripped = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![vec![1, 2]], vec![])
            .expect("valid draft");
        stripped.amm.clear();
        assert!(matches!(
            ledger.apply(&stripped),
            Err(LedgerError::AmmRoot { .. })
        ));

        // The same holds for a renunciation moved out of its list.
        let mut moved = ledger
            .draft(vec![], vec![], vec![], vec![vec![8, 8]])
            .expect("valid draft");
        moved.renounces.clear();
        assert!(matches!(
            ledger.apply(&moved),
            Err(LedgerError::IssuanceRoot { .. })
        ));

        let mut wrong = ledger.draft(vec![], vec![], vec![], vec![]).expect("valid draft");
        wrong.header.height = 99;
        assert!(matches!(
            ledger.apply(&wrong),
            Err(LedgerError::Height { .. })
        ));
    }

    #[test]
    fn validator_changes_move_the_set_and_are_committed() {
        let mut ledger = Ledger::new(TestHasher);
        assert!(ledger.validators().is_empty(), "a fresh chain declares no validators");

        let block = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(1))])
            .expect("draft");
        ledger.apply(&block).expect("apply");
        assert!(ledger.validators().contains(&committed(1)));

        // The header is the commitment: a block that claims another set is
        // refused, and nothing moves.
        let mut lying = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(2))])
            .expect("draft");
        lying.header.validators_root = [9u8; 32];
        assert!(matches!(
            ledger.apply(&lying),
            Err(LedgerError::ValidatorsRoot { .. })
        ));
        assert!(!ledger.validators().contains(&committed(2)));

        // A change stripped from the body no longer reproduces the header.
        let mut stripped = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(3))])
            .expect("draft");
        stripped.validator_changes.clear();
        assert!(matches!(
            ledger.apply(&stripped),
            Err(LedgerError::ValidatorsRoot { .. })
        ));

        // Ambiguous changes are refused when the block is built.
        assert_eq!(
            ledger
                .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(1))])
                .expect_err("already a member"),
            LedgerError::ValidatorExists(committed(1))
        );
        assert_eq!(
            ledger
                .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Remove([7u8; 32])])
                .expect_err("not a member"),
            LedgerError::ValidatorUnknown([7u8; 32])
        );

        // Removal is a change like any other, but the last validator cannot
        // be removed: an empty set disables the producer check entirely.
        assert_eq!(
            ledger
                .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Remove(committed(1))])
                .expect_err("the last validator stays"),
            LedgerError::ValidatorSetEmpty
        );
        assert!(ledger.validators().contains(&committed(1)));
    }

    #[test]
    fn a_removed_then_readded_validator_keeps_its_key() {
        let mut ledger = Ledger::new(TestHasher);
        let genesis = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(1))])
            .expect("draft");
        ledger.apply(&genesis).expect("apply");
        assert_eq!(ledger.validator_key(&committed(1)), Some(key(1).as_slice()));

        // One block may remove a member and add it back: the set ends where
        // it started, so the key the re-add declared must not be forgotten.
        let block = ledger
            .draft_with(
                vec![],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![
                    ValidatorChange::Remove(committed(1)),
                    ValidatorChange::Add(key(1)),
                ],
            )
            .expect("draft");
        ledger.apply(&block).expect("apply");
        assert!(ledger.validators().contains(&committed(1)));
        assert_eq!(
            ledger.validator_key(&committed(1)),
            Some(key(1).as_slice()),
            "the re-add restores the key"
        );
        assert!(ledger.active_validator_keys().is_some());
    }

    #[test]
    fn a_validator_change_is_effective_only_after_the_delay() {
        let mut ledger = Ledger::new(TestHasher);
        // The genesis block establishes the base set immediately.
        let block = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(1))])
            .expect("draft");
        ledger.apply(&block).expect("apply");
        assert!(ledger.active_validators().contains(&committed(1)));
        // A later change is committed at once (the header sees it) and
        // effective only after the delay.
        let block = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(2))])
            .expect("draft");
        ledger.apply(&block).expect("apply");
        assert!(ledger.validators().contains(&committed(2)));
        assert!(!ledger.active_validators().contains(&committed(2)), "not yet effective");
        for _ in 1..VALIDATOR_DELAY {
            let block = ledger.draft(vec![], vec![], vec![], vec![]).expect("draft");
            ledger.apply(&block).expect("apply");
        }
        assert_eq!(
            ledger.active_validators(),
            ledger.validators(),
            "after the delay the change decides authority"
        );
    }

    #[test]
    fn a_genesis_set_decides_authority_from_the_first_block() {
        let genesis: BTreeSet<Node> = [[9u8; 32]].into_iter().collect();
        let mut ledger =
            Ledger::with_genesis(TestHasher, network_id(&TestHasher, "devnet"), genesis.clone());
        assert_eq!(ledger.active_validators(), &genesis);
        let block = ledger.draft(vec![], vec![], vec![], vec![]).expect("draft");
        ledger.apply(&block).expect("apply");
        assert!(ledger.active_validators().contains(&[9u8; 32]));
    }

    #[test]
    fn a_stripped_validator_change_is_refused() {
        let mut ledger = Ledger::new(TestHasher);
        let genesis = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(1))])
            .expect("draft");
        ledger.apply(&genesis).expect("apply");
        let mut block = ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(2))])
            .expect("draft");
        // The header commits to the set this block produced, so a body that
        // lost its declared change no longer matches its own header.
        block.validator_changes.clear();
        assert!(matches!(
            ledger.apply(&block),
            Err(LedgerError::ValidatorsRoot { .. })
        ));
        assert!(!ledger.validators().contains(&committed(2)));
    }

    #[test]
    fn replay_reproduces_the_effective_set() {
        let mut ledger = Ledger::new(TestHasher);
        let mut blocks = vec![ledger
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(key(1))])
            .expect("draft")];
        ledger.apply(&blocks[0]).expect("apply");
        for _ in 0..VALIDATOR_DELAY + 2 {
            let block = ledger.draft(vec![], vec![], vec![], vec![]).expect("draft");
            ledger.apply(&block).expect("apply");
            blocks.push(block);
        }
        let mut replayed = Ledger::new(TestHasher);
        for block in &blocks {
            replayed.apply(block).expect("replay");
        }
        assert_eq!(replayed.validators(), ledger.validators());
        assert_eq!(replayed.active_validators(), ledger.active_validators());
    }

    /// Replaying only validator state must give the same active set at every
    /// height as applying whole blocks: that is what the node's producer check
    /// replays.
    #[test]
    fn apply_validators_matches_apply_at_every_height() {
        let mut full = Ledger::new(TestHasher);
        let mut light = Ledger::new(TestHasher);
        let mut changes: Vec<Vec<ValidatorChange>> = vec![vec![ValidatorChange::Add(key(1))]];
        for round in 2..=70u8 {
            changes.push(if round % 17 == 0 {
                vec![ValidatorChange::Add(key(round))]
            } else if round == 23 {
                vec![ValidatorChange::Remove(committed(1))]
            } else {
                Vec::new()
            });
        }
        for round_changes in changes {
            let block = full
                .draft_with(vec![], vec![], vec![], vec![], vec![], round_changes.clone())
                .expect("draft");
            full.apply(&block).expect("apply");
            light.apply_validators(&round_changes).expect("validators");
            assert_eq!(
                full.active_validators(),
                light.active_validators(),
                "active set after height {}",
                full.header().height
            );
            assert_eq!(full.validators(), light.validators());
            assert_eq!(full.validator_key(&committed(1)), light.validator_key(&committed(1)));
        }
    }

    #[test]
    fn rejected_block_leaves_state_untouched() {
        let hasher = TestHasher;
        let mut ledger = Ledger::new(hasher);
        let before_tip = ledger.tip();
        let before_count = ledger.note_count();
        let mut block = ledger
            .draft(vec![[1u8; 32]], vec![], vec![], vec![])
            .expect("valid draft");
        block.header.prev = [0u8; 32];
        assert!(ledger.apply(&block).is_err());
        assert_eq!(ledger.tip(), before_tip);
        assert_eq!(ledger.note_count(), before_count);
    }
}
