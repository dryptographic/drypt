//! drypt-node: the JSON-RPC node over the drypt ledger.
//!
//! One handler serves every surface (Tauri shell and web portal) through the
//! contract in `drypt-rpc`. Blocks arrive hex-encoded, decode canonically, and
//! apply transactionally: a rejected block changes nothing.

#![forbid(unsafe_code)]

use std::{collections::{BTreeMap, BTreeSet}, path::Path};

use drypt_amm::{AmmState, Side};
use drypt_asset::{Asset, AssetError, AssetId, Mint, Registry, Renounce};
use drypt_consensus::{Attestation, Chain, Finality, Insert, ValidatorSet, genesis_digest};
use drypt_crypto::{Blake3Hasher, dsa_sign, dsa_verify, dsa_verifying_key};
use drypt_ledger::{Block, Ledger, NodeHasher, ValidatorChange, network_id, validators_root};
use drypt_rpc::{
    AssetSeries, AssetView, BlockHead, BlockView, BlockWindow, MAX_BLOCK_WINDOW, NoteView,
    NullifierView, PROTOCOL_VERSION, PoolView, Request, Response, RpcError, SeriesPoint, Status,
    decode_request, encode_response,
};

mod store;
use store::{BlockLog, FinalizedHead};
pub use store::{BLOCKS_FILE, StoreError};

/// Domain for a producer's key commitment, which the header carries.
pub const DOMAIN_PRODUCER: &[u8] = drypt_ledger::DOMAIN_VALIDATOR;

/// The commitment a header carries for a producer's verifying key.
///
/// One definition, in the ledger, because a replayed chain must derive the
/// same commitment the producer signed under (ADR 0021).
pub fn producer_commitment(verifying_key: &[u8]) -> [u8; 32] {
    drypt_ledger::validator_commitment(&Blake3Hasher, verifying_key)
}

/// The registry state before a block's rules ran, so a block the chain or the
/// log then refuses can be rolled back exactly. Each section is `None` when
/// the block did not touch it, so a note-only block copies nothing.
struct Rollback {
    assets: Option<Registry>,
    amm: Option<AmmState>,
}

/// One applied block as the contract's client view.
fn block_view(block: &Block) -> BlockView {
    BlockView {
        height: block.header.height,
        id: hex::encode(block.header.id(&Blake3Hasher)),
        prev: hex::encode(block.header.prev),
        notes_root: hex::encode(block.header.notes_root),
        nullifier_root: hex::encode(block.header.nullifier_root),
        notes: block.notes.iter().map(hex::encode).collect(),
        nullifiers: block.nullifiers.iter().map(hex::encode).collect(),
        encoded: hex::encode(block.encode()),
    }
}

/// One applied block without its payload.
fn block_head(block: &Block, observed_at: Option<u64>) -> BlockHead {
    BlockHead {
        height: block.header.height,
        id: hex::encode(block.header.id(&Blake3Hasher)),
        notes: block.notes.len() as u64,
        nullifiers: block.nullifiers.len() as u64,
        observed_at,
    }
}

/// Most points one asset's supply history returns. A mint is rare, so this
/// only trims a chain that has minted the same asset hundreds of times; the
/// shape is kept by sampling evenly and always keeping the latest total.
pub const MAX_SERIES_POINTS: usize = 128;

/// Wall clock in Unix milliseconds, the unit every observed-at value uses.
///
/// std's clock panics on wasm32-unknown-unknown, so the in-page node reads
/// the JavaScript clock there; the native build keeps the system clock.
#[cfg(target_arch = "wasm32")]
fn now_ms() -> u64 {
    js_sys::Date::now() as u64
}

/// Wall clock in Unix milliseconds, the unit every observed-at value uses.
#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Evenly thins a monotonic series, keeping the first point, the last total
/// and enough points in between to read the shape.
fn downsample(mut points: Vec<SeriesPoint>) -> Vec<SeriesPoint> {
    if points.len() <= MAX_SERIES_POINTS {
        return points;
    }
    let last = points.pop().expect("a series longer than the cap is not empty");
    let step = points.len().div_ceil(MAX_SERIES_POINTS - 1);
    let mut kept: Vec<SeriesPoint> = points
        .into_iter()
        .enumerate()
        .filter(|(index, _)| index % step == 0)
        .map(|(_, point)| point)
        .collect();
    kept.push(last);
    kept
}

/// One registry entry as the contract's client view.
fn asset_view(asset: &Asset) -> AssetView {
    AssetView {
        id: hex::encode(asset.id),
        name: asset.descriptor.name.clone(),
        symbol: asset.descriptor.symbol.clone(),
        decimals: asset.descriptor.decimals,
        minted: asset.minted.to_string(),
        policy: asset
            .descriptor
            .policy
            .as_ref()
            .map(|policy| policy.keys().iter().map(hex::encode).collect())
            .unwrap_or_default(),
        threshold: asset
            .descriptor
            .policy
            .as_ref()
            .map_or(0, |policy| policy.threshold() as u8),
        cap: asset.descriptor.cap.map(|cap| cap.to_string()),
        remaining: asset.remaining().map(|remaining| remaining.to_string()),
        mint_limit: match asset.descriptor.rule {
            drypt_asset::IssuanceRule::PerMint { limit } => Some(limit.to_string()),
            drypt_asset::IssuanceRule::Open => None,
        },
        renounced: asset.renounced,
    }
}

/// Parses hex bytes, naming the field in the error.
fn bytes(raw: &str, what: &str) -> Result<Vec<u8>, RpcError> {
    hex::decode(raw).map_err(|_| RpcError::new(RpcError::PARSE_ERROR, format!("{what} is not hex")))
}

/// Parses one 32-byte hex node, naming the field in the error.
fn node(raw: &str, what: &str) -> Result<[u8; 32], RpcError> {
    let bytes = bytes(raw, what)?;
    <[u8; 32]>::try_from(bytes.as_slice())
        .map_err(|_| RpcError::new(RpcError::PARSE_ERROR, format!("{what} must be 32 bytes")))
}

/// Enforces the AMM rule over a block's pool records.
///
/// Each record is applied to the prior state, and the note movement the rule
/// derives must be the one the block carries: a created commitment has to be
/// in the block's notes and a revealed nullifier in its nullifiers. A record
/// therefore cannot move a note the block does not, and the note lists cannot
/// hide a movement.
fn apply_amm(
    amm: &mut AmmState,
    records: &[Vec<u8>],
    notes: &[drypt_ledger::Node],
    nullifiers: &[drypt_ledger::Node],
) -> Result<(), String> {
    if records.is_empty() {
        return Ok(());
    }
    let notes: BTreeSet<[u8; 32]> = notes.iter().copied().collect();
    let nullifiers: BTreeSet<[u8; 32]> = nullifiers.iter().copied().collect();
    for (index, raw) in records.iter().enumerate() {
        let effect = amm
            .apply(raw)
            .map_err(|error| format!("amm record {index}: {error}"))?;
        for created in effect.created {
            if !notes.contains(&created) {
                return Err(format!(
                    "amm record {index}: note {} is not in the block",
                    hex::encode(created)
                ));
            }
        }
        for spent in effect.spent {
            if !nullifiers.contains(&spent) {
                return Err(format!(
                    "amm record {index}: nullifier {} is not in the block",
                    hex::encode(spent)
                ));
            }
        }
    }
    Ok(())
}

/// Enforces the issuance rule over a block's mint records.
///
/// Every record must decode, be authorised by the issuer named in its own
/// descriptor, be new, and back a note commitment the same block creates:
/// an authorisation cannot be separated from the note it minted.
///
/// `Registry::apply_mint` validates before it mutates, so a refused record
/// leaves the registry unchanged and no whole-registry copy is needed per
/// record; callers that need block-level atomicity snapshot once per block.
fn apply_mints(
    assets: &mut Registry,
    notes: &[[u8; 32]],
    records: &[Vec<u8>],
) -> Result<(), AssetError> {
    if records.is_empty() {
        return Ok(());
    }
    let notes: BTreeSet<[u8; 32]> = notes.iter().copied().collect();
    for raw in records {
        let mint = Mint::decode(raw)?;
        if !notes.contains(&mint.commitment) {
            return Err(AssetError::UnbackedMint(mint.commitment));
        }
        assets.apply_mint(&mint)?;
    }
    Ok(())
}

/// Enforces the renunciation rule over a block's renounce records.
///
/// Every record must decode, be signed by the issuer named in its own
/// descriptor, and name a registered asset: a renounce can only ever end a
/// real mint, never create one.
fn apply_renounces(assets: &mut Registry, records: &[Vec<u8>]) -> Result<(), AssetError> {
    for raw in records {
        let renounce = Renounce::decode(raw)?;
        assets.apply_renounce(&renounce)?;
    }
    Ok(())
}

/// A running node: chain state plus the commitment index clients query.
#[derive(Clone, Debug)]
pub struct Node {
    /// Every block this node has accepted, as a parent-linked tree with one
    /// canonical tip: fork choice and the finalized checkpoint live here.
    chain: Chain,
    commitments: BTreeMap<[u8; 32], u64>,
    /// The fungible asset registry this node serves. The native unit is always
    /// present. Issuance is consensus state: every mint record in a block is
    /// verified and accumulated here, and the registry is rebuilt from the
    /// block log on open. Descriptors and the native faucet total are devnet
    /// sandbox state, journaled separately.
    assets: Registry,
    /// The minted AMM pools this chain holds. Like the registry it is
    /// consensus state: every block's AMM records are applied here and the
    /// whole thing is rebuilt from the block log on open.
    amm: AmmState,
    /// The durable block log, when this node was opened on a data directory.
    store: Option<BlockLog>,
    /// When each block was first seen, Unix ms, keyed by block id. A block
    /// off the canonical branch keeps its time too, so a reorg back to it
    /// does not invent a new one. None is a legacy log line written before
    /// arrival times were recorded.
    seen_at: BTreeMap<[u8; 32], Option<u64>>,
    /// The validator set a restricted network accepts blocks from, as key
    /// commitments. Empty is the open devnet, where anyone may extend.
    producers: BTreeSet<[u8; 32]>,
    /// This node's producing key, when it is one of them.
    producer_seed: Option<[u8; 32]>,
    /// The validator set as verifying keys, when this node was configured
    /// with one: the same members `producers` names by commitment. Empty on
    /// an open network.
    validators: ValidatorSet,
    /// Attestations collected and the highest block a quorum signed off.
    finality: Finality,
    /// The durable finalized-head checkpoint, on a data directory.
    finalized_head: Option<FinalizedHead>,
    /// The latest attestation this node made, hex-encoded, for relay.
    last_attestation: Option<String>,
    /// The certificate that last advanced the finalized head, hex-encoded:
    /// what a peer re-verifies to reach the same quorum itself.
    last_certificate: Option<String>,
}

impl Default for Node {
    fn default() -> Self {
        Self::new()
    }
}

impl Node {
    /// Fresh in-memory node at genesis on the devnet's chain id.
    pub fn new() -> Self {
        Self::new_with_chain(network_id(&Blake3Hasher, "devnet"))
    }

    /// Fresh in-memory node at genesis on the network `chain_id` names.
    pub fn new_with_chain(chain_id: [u8; 32]) -> Self {
        Self {
            chain: Chain::with_chain(chain_id),
            commitments: BTreeMap::new(),
            assets: Registry::new(),
            amm: AmmState::new(),
            store: None,
            seen_at: BTreeMap::new(),
            producers: BTreeSet::new(),
            producer_seed: None,
            validators: ValidatorSet::new(Vec::new()),
            finality: Finality::default(),
            finalized_head: None,
            last_attestation: None,
            last_certificate: None,
        }
    }

    /// Opens (or creates) the node stored in `dir` and replays its chain.
    ///
    /// Every block in the log is re-applied through the same path a submitted
    /// block takes, so the commitment index is rebuilt exactly. A stored block
    /// that no longer applies means the log and this build disagree; that is
    /// reported as corruption, never skipped.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        Self::open_with_chain(dir, network_id(&Blake3Hasher, "devnet"))
    }

    /// Opens a data directory on the network `chain_id` names. A directory
    /// from another network fails closed: its first block names that network.
    pub fn open_with_chain(
        dir: impl AsRef<Path>,
        chain_id: [u8; 32],
    ) -> Result<Self, StoreError> {
        let (blocks, log) = BlockLog::open(dir.as_ref())?;
        let path = log.path().to_path_buf();
        let (head, finalized_head) = FinalizedHead::open(dir.as_ref())?;
        let mut node = Self {
            chain: Chain::with_chain(chain_id),
            commitments: BTreeMap::new(),
            assets: Registry::new(),
            amm: AmmState::new(),
            store: Some(log),
            seen_at: BTreeMap::new(),
            producers: BTreeSet::new(),
            producer_seed: None,
            validators: ValidatorSet::new(Vec::new()),
            finality: Finality::default(),
            finalized_head: Some(finalized_head),
            last_attestation: None,
            last_certificate: None,
        };
        for (index, (block, observed_at)) in blocks.iter().enumerate() {
            if let Err(error) = node.apply(block, *observed_at) {
                return Err(StoreError::Corrupt {
                    path,
                    line: index as u64 + 1,
                    reason: error,
                });
            }
        }
        // A stored head is a checkpoint this node wrote after verifying a
        // certificate. It is only usable if it still names a block on the
        // replayed chain; anything else is corruption, reported not ignored.
        if let Some((block, height)) = head {
            let corrupt = |reason: String| StoreError::Corrupt {
                path: node
                    .finalized_head
                    .as_ref()
                    .expect("just set")
                    .path()
                    .to_path_buf(),
                line: 1,
                reason,
            };
            let on_chain = node.block_at(height).map(|stored| stored.header.id(&Blake3Hasher));
            if on_chain != Some(block) {
                return Err(corrupt(
                    "the finalized head is not a block on this chain".to_owned(),
                ));
            }
            node.finality.restore(block, height);
            // The checkpoint is the tree's finality too: no later insert may
            // reorg away from it.
            node.chain
                .finalize(block)
                .map_err(|error| corrupt(error.to_string()))?;
        }
        Ok(node)
    }

    /// Applies a block's issuance and AMM rules to the live registries.
    ///
    /// The registries are mutated in place and restored on error, so a refused
    /// block never leaves partial state. A section the block does not carry
    /// costs nothing: no snapshot is taken for an empty rule, which is what
    /// keeps replay of note-only blocks linear in their notes. Returns the
    /// pre-block state so a later refusal (the log or the chain) can restore
    /// it too.
    fn apply_rules(&mut self, block: &Block) -> Result<Rollback, String> {
        let mut rollback = Rollback {
            assets: None,
            amm: None,
        };
        if !block.mints.is_empty() || !block.renounces.is_empty() {
            let assets = self.assets.clone();
            if let Err(error) = apply_mints(&mut self.assets, &block.notes, &block.mints)
                .and_then(|()| apply_renounces(&mut self.assets, &block.renounces))
            {
                self.assets = assets;
                return Err(error.to_string());
            }
            rollback.assets = Some(assets);
        }
        if !block.amm.is_empty() {
            let amm = self.amm.clone();
            if let Err(error) =
                apply_amm(&mut self.amm, &block.amm, &block.notes, &block.nullifiers)
            {
                if let Some(assets) = rollback.assets {
                    self.assets = assets;
                }
                self.amm = amm;
                return Err(error);
            }
            rollback.amm = Some(amm);
        }
        Ok(rollback)
    }

    /// Restores the registries captured before a block's rules ran.
    fn rollback(&mut self, rollback: Rollback) {
        if let Some(assets) = rollback.assets {
            self.assets = assets;
        }
        if let Some(amm) = rollback.amm {
            self.amm = amm;
        }
    }

    /// Applies one block and indexes its notes: the single mutation point.
    ///
    /// The issuance rule runs first on a registry copy, so a block that the
    /// ledger accepts can never leave an unverified mint behind.
    fn apply(&mut self, block: &Block, observed_at: Option<u64>) -> Result<(), String> {
        // Replay happens before the network's policy is known: the seal must
        // still be self-consistent, but membership is checked later by
        // [`Self::verify_producers`] once the set is configured.
        self.check_seal(block)?;
        let first = self.chain.ledger().note_count();
        let rollback = self.apply_rules(block)?;
        let id = block.header.id(&Blake3Hasher);
        match self.chain.insert(block.clone()).map_err(|error| error.to_string()) {
            // Replay and submission walk one chain: a stored block that is
            // already known, or joins another branch, is corruption.
            Ok(Insert::Best { reorg: false, .. }) => {}
            Ok(other) => {
                self.rollback(rollback);
                return Err(format!("stored block does not extend the chain: {other}"));
            }
            Err(error) => {
                self.rollback(rollback);
                return Err(error);
            }
        }
        self.index_notes(block, first);
        self.seen_at.insert(id, observed_at);
        Ok(())
    }

    /// Records where a just-applied block's notes landed in the chain.
    fn index_notes(&mut self, block: &Block, first: u64) {
        for (offset, note) in block.notes.iter().enumerate() {
            self.commitments
                .entry(*note)
                .or_insert(first + offset as u64);
        }
    }

    /// Restricts block production to `keys` (verifying keys). Empty reopens
    /// the devnet, where any peer may extend the chain.
    pub fn set_producers(&mut self, keys: impl IntoIterator<Item = Vec<u8>>) {
        let keys: Vec<Vec<u8>> = keys.into_iter().collect();
        self.producers = keys.iter().map(|key| producer_commitment(key)).collect();
        self.validators = ValidatorSet::new(keys);
    }

    /// This node's producing key, or None when it only follows.
    pub fn set_producer_seed(&mut self, seed: Option<[u8; 32]>) {
        self.producer_seed = seed;
    }

    /// Whether a block may extend this chain.
    ///
    /// On an open devnet: always. On a restricted network: the header's
    /// producer commitment must be a member's, the carried key must hash to
    /// it, and the seal must be that key's signature over the header's seal
    /// message; which names the chain id, so a seal never crosses networks.
    fn check_producer(&self, block: &Block) -> Result<(), String> {
        self.check_producer_against(block, self.active_validators())
    }

    /// [`Self::check_producer`] against an explicit validator set: the tip's
    /// for a new block, or the replayed set at each height when verifying.
    fn check_producer_against(
        &self,
        block: &Block,
        validators: &BTreeSet<[u8; 32]>,
    ) -> Result<(), String> {
        if self.producers.is_empty() {
            // On an open network a seal means nothing, and an uncommitted
            // field could be rewritten by a relay without changing the block
            // id. The only canonical form is no producer fields at all.
            if !block.producer_key.is_empty() || !block.seal.is_empty() {
                return Err("this network is open: a block carries no producer fields".to_owned());
            }
            if block.header.producer != Blake3Hasher.empty() {
                return Err("this network is open: a block names no producer".to_owned());
            }
            return Ok(());
        }
        if block.producer_key.is_empty() || block.seal.is_empty() {
            return Err("the block is not sealed by a producer".to_owned());
        }
        let commitment = producer_commitment(&block.producer_key);
        if block.header.producer != commitment {
            return Err("the block's producer key does not match its header".to_owned());
        }
        if !self.producers.contains(&commitment) {
            return Err("the block is not produced by a known validator".to_owned());
        }
        // The chain's own set, once a block has declared one, is the second
        // gate: local policy and consensus state must both name the producer.
        if !validators.is_empty() && !validators.contains(&commitment) {
            return Err("the block's producer is not in the chain's validator set".to_owned());
        }
        if !dsa_verify(
            &block.producer_key,
            &block.header.seal_message(&Blake3Hasher),
            &block.seal,
        ) {
            return Err("the block seal is not signed by its producer".to_owned());
        }
        Ok(())
    }

    /// The set-independent half of the producer check: a block either carries
    /// no producer fields at all, or a key that hashes to its header
    /// commitment and a seal that key signed. Which keys are allowed is
    /// policy, checked once the network's set is known.
    fn check_seal(&self, block: &Block) -> Result<(), String> {
        if block.producer_key.is_empty() && block.seal.is_empty() {
            if block.header.producer != Blake3Hasher.empty() {
                return Err("the block names a producer but carries no key".to_owned());
            }
            return Ok(());
        }
        if block.producer_key.is_empty() || block.seal.is_empty() {
            return Err("the block carries half a producer seal".to_owned());
        }
        if block.header.producer != producer_commitment(&block.producer_key) {
            return Err("the block's producer key does not match its header".to_owned());
        }
        if !dsa_verify(
            &block.producer_key,
            &block.header.seal_message(&Blake3Hasher),
            &block.seal,
        ) {
            return Err("the block seal is not signed by its producer".to_owned());
        }
        Ok(())
    }

    /// Re-checks every stored block against the configured producer set and
    /// the validator set of its own height.
    ///
    /// A data directory is opened before the network's policy is known, so a
    /// node that restricts production verifies its whole chain once the set
    /// is configured; and refuses to serve a directory from another network.
    /// The validator set can change between blocks, so it is replayed block by
    /// block: checking every block against the tip's set would be wrong after
    /// a rotation. Only validator state is replayed (no note tree, no
    /// nullifier fold), because that is all this check reads.
    pub fn verify_producers(&self) -> Result<(), String> {
        let mut ledger = Ledger::with_chain(Blake3Hasher, self.chain.ledger().chain_id());
        for block in self.chain.blocks() {
            self.check_producer_against(block, ledger.active_validators())?;
            ledger
                .apply_validators(&block.validator_changes)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// The chain from `from` (1-based height), at most `count` blocks.
    ///
    /// This is the peer-sync window: a follower asks by height, not by id,
    /// because it does not know the ids of the branch it is missing. Reads by
    /// height instead of materialising the whole canonical branch.
    pub fn blocks_from(&self, from: u64, count: usize) -> Vec<Block> {
        if from == 0 || count == 0 {
            return Vec::new();
        }
        let mut blocks = Vec::with_capacity(count.min(MAX_BLOCK_WINDOW as usize));
        for offset in 0..count {
            let Some(height) = from.checked_add(offset as u64) else {
                break;
            };
            let Some(block) = self.chain.block_at(height) else {
                break;
            };
            blocks.push(block.clone());
        }
        blocks
    }

    /// Replaces this chain's tip with `branch`, a longer chain that shares a
    /// prefix with it, refusing any branch that would orphan a finalized
    /// block.
    ///
    /// `branch` is a whole chain from genesis (what [`Self::blocks_from`]
    /// returns). The shared prefix is kept byte for byte; everything above the
    /// fork point replays through the same checks a submitted block takes. On
    /// success the block log is rewritten atomically and the in-memory state
    /// swapped; on any error nothing changes. Returns the new height.
    ///
    /// A reorg is a follower operation: it does not attest the new tip, and a
    /// witness collected on the old branch is dropped, never relayed.
    pub fn reorg(&mut self, branch: &[Block]) -> Result<u64, String> {
        let canonical = self.chain.canonical();
        let fork = canonical
            .iter()
            .zip(branch)
            .take_while(|(held, incoming)| {
                held.header.id(&Blake3Hasher) == incoming.header.id(&Blake3Hasher)
            })
            .count();
        // Finality outranks fork choice: the finalized block may never be
        // dropped, so a branch forking below it is refused outright.
        if let Some((_, height)) = self.finality.finalized() {
            if (fork as u64) < height {
                return Err(format!(
                    "the branch forks at height {fork}, below the finalized height {height}"
                ));
            }
        }
        if branch.len() <= canonical.len() {
            return Err("the branch is not longer than this chain".to_owned());
        }
        // Rebuild on a scratch node: the shared prefix replays as stored blocks
        // do, and the branch above it takes the full submission checks.
        let mut rebuilt = Self::new_with_chain(self.chain.ledger().chain_id());
        rebuilt.producers = self.producers.clone();
        rebuilt.validators = self.validators.clone();
        rebuilt.producer_seed = self.producer_seed;
        rebuilt.finality = self.finality.clone();
        // Each block is checked against the validator set of its own height
        // while it is replayed, which is what `verify_producers` does after
        // the fact, so the whole chain is applied once, not twice.
        for block in &canonical[..fork] {
            let at = self
                .seen_at
                .get(&block.header.id(&Blake3Hasher))
                .copied()
                .flatten();
            rebuilt.check_producer_against(block, rebuilt.chain.ledger().active_validators())?;
            rebuilt
                .apply(block, at)
                .map_err(|error| format!("replaying the shared prefix: {error}"))?;
        }
        for block in &branch[fork..] {
            rebuilt.check_producer_against(block, rebuilt.chain.ledger().active_validators())?;
            rebuilt.check_producer(block)?;
            rebuilt.check_finality(block)?;
            rebuilt
                .apply(block, Some(now_ms()))
                .map_err(|error| format!("applying the branch: {error}"))?;
        }
        // Persist before committing to memory: a restart can never see a log
        // that disagrees with what this node reported.
        if let Some(log) = &self.store {
            log.rewrite(&rebuilt.log_entries())
                .map_err(|error| error.to_string())?;
        }
        self.chain = rebuilt.chain;
        self.commitments = rebuilt.commitments;
        self.assets = rebuilt.assets;
        self.amm = rebuilt.amm;
        self.seen_at = rebuilt.seen_at;
        self.last_attestation = None;
        Ok(self.height())
    }

    /// The chain state.
    pub fn ledger(&self) -> &Ledger<Blake3Hasher> {
        self.chain.ledger()
    }

    /// The current chain height.
    pub fn height(&self) -> u64 {
        self.chain.best_height()
    }

    /// When this node first saw the tip block, Unix milliseconds. None at
    /// genesis, or when the tip came from a legacy log line with no time.
    pub fn tip_observed_at(&self) -> Option<u64> {
        self.seen_at.get(&self.chain.best()).copied().flatten()
    }

    /// The canonical block at `height` (1-based), if the chain reaches it.
    fn block_at(&self, height: u64) -> Option<&Block> {
        self.chain.block_at(height)
    }

    /// The canonical chain and arrival times, as the durable log stores them.
    fn log_entries(&self) -> Vec<(Block, Option<u64>)> {
        Self::log_entries_for(&self.chain, &self.seen_at)
    }

    /// [`Self::log_entries`] for a chain that is not installed yet: a rewrite
    /// must be built from the branch being adopted, not the one being left.
    fn log_entries_for(
        chain: &Chain,
        seen_at: &BTreeMap<[u8; 32], Option<u64>>,
    ) -> Vec<(Block, Option<u64>)> {
        chain
            .canonical()
            .into_iter()
            .map(|block| {
                let at = seen_at
                    .get(&block.header.id(&Blake3Hasher))
                    .copied()
                    .flatten();
                (block.clone(), at)
            })
            .collect()
    }

    /// Replaces the derived state with the canonical branch's.
    ///
    /// The commitment index, the asset registry and the AMM pools are all a
    /// pure function of the canonical blocks, so a reorg can never leave one
    /// branch's mints or pools behind.
    fn rebuild(&mut self) -> Result<(), String> {
        let (commitments, assets, amm) = Self::derive(&self.chain)?;
        self.commitments = commitments;
        self.assets = assets;
        self.amm = amm;
        Ok(())
    }

    /// Derives the commitment index and the consensus registries by replaying
    /// a chain's canonical branch.
    #[allow(clippy::type_complexity)]
    fn derive(
        chain: &Chain,
    ) -> Result<(BTreeMap<[u8; 32], u64>, Registry, AmmState), String> {
        let mut commitments = BTreeMap::new();
        let mut assets = Registry::new();
        let mut amm = AmmState::new();
        let mut index = 0u64;
        for block in chain.canonical() {
            apply_mints(&mut assets, &block.notes, &block.mints)
                .map_err(|error| error.to_string())?;
            apply_renounces(&mut assets, &block.renounces).map_err(|error| error.to_string())?;
            apply_amm(&mut amm, &block.amm, &block.notes, &block.nullifiers)?;
            for note in &block.notes {
                commitments.entry(*note).or_insert(index);
                index += 1;
            }
        }
        Ok((commitments, assets, amm))
    }

    /// The asset registry this node serves.
    pub fn assets(&self) -> &Registry {
        &self.assets
    }

    /// Mutable registry access for the devnet sandbox: descriptor registration
    /// and the native faucet. Issued assets are minted by submitting a block,
    /// never by editing the registry.
    pub fn assets_mut(&mut self) -> &mut Registry {
        &mut self.assets
    }

    /// The minted AMM pools this chain holds.
    pub fn amm(&self) -> &AmmState {
        &self.amm
    }

    /// Every minted pool as the contract's client view, ordered by pair.
    fn pools(&self) -> Vec<PoolView> {
        self.amm
            .list()
            .map(|(key, pool)| PoolView {
                key: hex::encode(pool.program().id()),
                pair: vec![
                    hex::encode(key.pair().first()),
                    hex::encode(key.pair().second()),
                ],
                venue: hex::encode(key.venue()),
                reserve_a: pool.total(Side::A).to_string(),
                reserve_b: pool.total(Side::B).to_string(),
                notes_a: pool.notes(Side::A).len() as u64,
                notes_b: pool.notes(Side::B).len() as u64,
            })
            .collect()
    }

    /// Forgets sandbox registrations and faucet totals, then re-derives what
    /// the chain proves. Issuance cannot be reset away.
    pub fn reset_assets(&mut self) {
        let mut assets = Registry::new();
        for block in self.chain.canonical() {
            // Stored blocks passed this rule when they were applied.
            if apply_mints(&mut assets, &block.notes, &block.mints).is_err()
                || apply_renounces(&mut assets, &block.renounces).is_err()
            {
                debug_assert!(false, "a stored block failed the issuance rule");
            }
        }
        self.assets = assets;
    }

    /// Serve one request.
    pub fn handle(&mut self, request: Request) -> Response {
        match request {
            Request::Status => Response::Status(self.status()),
            Request::Note { commitment } => self.note(&commitment),
            Request::Block { height } => Response::Block(self.block(height)),
            Request::Blocks { from, count } => Response::Blocks(self.blocks_window(from, count)),
            Request::Series => Response::Series(self.asset_series()),
            Request::Nullifier { nullifier } => self.nullifier(&nullifier),
            Request::Assets => Response::Assets(self.assets.list().map(asset_view).collect()),
            Request::Asset { id } => self.asset(&id),
            Request::Pools => Response::Pools(self.pools()),
            Request::Draft {
                notes,
                nullifiers,
                mints,
                renounces,
                amm,
            } => self.draft(&notes, &nullifiers, &mints, &renounces, &amm),
            Request::Submit { block } => self.submit(&block),
            Request::Attest { attestation } => self.attestation(&attestation),
            Request::Witness => self.witness(),
            Request::Certificate => self.certificate(),
        }
    }

    /// Serves one JSON request and returns one JSON response.
    ///
    /// The single string-in, string-out facade every surface shares: the
    /// wasm bindings, the HTTP server and the Tauri commands. Malformed JSON
    /// becomes a structured parse error rather than a panic.
    pub fn handle_json(&mut self, request: &str) -> String {
        let response = match decode_request(request) {
            Ok(request) => self.handle(request),
            Err(error) => Response::Error(RpcError::new(RpcError::PARSE_ERROR, error.to_string())),
        };
        encode_response(&response).unwrap_or_else(|_| {
            String::from(r#"{"error":{"code":-32603,"message":"serialization failure"}}"#)
        })
    }

    fn status(&self) -> Status {
        let finalized = self.finality.finalized();
        Status {
            protocol: PROTOCOL_VERSION.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            height: self.chain.ledger().header().height,
            notes: self.chain.ledger().note_count(),
            notes_root: hex::encode(self.chain.ledger().notes_root()),
            nullifier_root: hex::encode(self.chain.ledger().nullifier_root()),
            tip: hex::encode(self.chain.ledger().tip()),
            chain_id: hex::encode(self.chain.ledger().chain_id()),
            finalized_height: finalized.map(|(_, height)| height),
            finalized_block: finalized.map(|(block, _)| hex::encode(block)),
        }
    }

    fn asset(&self, id: &str) -> Response {
        let id: AssetId = match node(id, "asset id") {
            Ok(id) => id,
            Err(error) => return Response::Error(error),
        };
        Response::Asset(self.assets.get(&id).map(asset_view))
    }

    fn note(&self, commitment: &str) -> Response {
        let node = match node(commitment, "commitment") {
            Ok(node) => node,
            Err(error) => return Response::Error(error),
        };
        Response::Note(self.commitments.get(&node).map(|&index| NoteView {
            commitment: hex::encode(node),
            index,
        }))
    }

    /// One block by height. Height 0 is the empty genesis state; no block
    /// exists there; and a height past the tip is `None`.
    fn block(&self, height: u64) -> Option<BlockView> {
        self.block_at(height).map(block_view)
    }

    /// A window of block summaries, oldest first, capped at the contract's
    /// [`MAX_BLOCK_WINDOW`]. `from` is clamped to the first real height and
    /// echoed back, so a client can page with `last height + 1`.
    fn blocks_window(&self, from: u64, count: u64) -> BlockWindow {
        let tip = self.chain.ledger().header().height;
        let from = from.max(1);
        let mut blocks = Vec::new();
        for offset in 0..count.min(MAX_BLOCK_WINDOW) {
            let Some(height) = from.checked_add(offset) else {
                break;
            };
            let Some(block) = self.chain.block_at(height) else {
                break;
            };
            let at = self
                .seen_at
                .get(&block.header.id(&Blake3Hasher))
                .copied()
                .flatten();
            blocks.push(block_head(block, at));
        }
        BlockWindow { from, tip, blocks }
    }

    /// Minted-supply history per registered asset, oldest first.
    ///
    /// A mint is chain state, so the whole series is re-derived from the block
    /// log: no index is trusted and a restart cannot change it. The native
    /// unit is excluded because its devnet faucet total is sandbox state, not
    /// chain state. `minted` is a decimal string because it is a `u128`.
    fn asset_series(&self) -> Vec<AssetSeries> {
        let mut totals: BTreeMap<AssetId, u128> = BTreeMap::new();
        let mut points: BTreeMap<AssetId, Vec<SeriesPoint>> = BTreeMap::new();
        // One walk of the canonical branch serves both the series and the
        // first known arrival time: `canonical()` rebuilds the whole path.
        let mut first_seen: Option<u64> = None;
        for block in self.chain.canonical() {
            let observed_at = self
                .seen_at
                .get(&block.header.id(&Blake3Hasher))
                .copied()
                .flatten();
            if first_seen.is_none() {
                first_seen = observed_at;
            }
            for raw in &block.mints {
                let Ok(mint) = Mint::decode(raw) else {
                    debug_assert!(false, "a stored block carried an undecodable mint");
                    continue;
                };
                let total = totals.entry(mint.asset).or_insert(0);
                *total = total.saturating_add(u128::from(mint.amount));
                points.entry(mint.asset).or_default().push(SeriesPoint {
                    height: block.header.height,
                    observed_at,
                    minted: total.to_string(),
                });
            }
        }
        // The zero total held from the first block this node saw until the
        // first mint, so the genesis point carries that first known time.
        self.assets
            .list()
            .filter(|asset| asset.id != drypt_asset::NATIVE_ASSET)
            .map(|asset| {
                let mut series = vec![SeriesPoint {
                    height: 0,
                    observed_at: first_seen,
                    minted: String::from("0"),
                }];
                series.extend(points.remove(&asset.id).unwrap_or_default());
                AssetSeries {
                    id: hex::encode(asset.id),
                    symbol: asset.descriptor.symbol.clone(),
                    decimals: asset.descriptor.decimals,
                    points: downsample(series),
                }
            })
            .collect()
    }

    /// Whether a nullifier is spent. Answered by nullifier alone: no
    /// commitment is ever linked to it.
    fn nullifier(&self, raw: &str) -> Response {
        match node(raw, "nullifier") {
            Ok(nullifier) => Response::Nullifier(NullifierView {
                nullifier: hex::encode(nullifier),
                spent: self.chain.ledger().is_spent(&nullifier),
            }),
            Err(error) => Response::Error(error),
        }
    }

    /// Assembles the next block without applying it. The header is computed
    /// from the current tip, so a client never reimplements the MMR.
    fn draft(
        &self,
        notes: &[String],
        nullifiers: &[String],
        mints: &[String],
        renounces: &[String],
        amm: &[String],
    ) -> Response {
        let mut parsed_notes = Vec::with_capacity(notes.len());
        for (index, raw) in notes.iter().enumerate() {
            match node(raw, &format!("note {index}")) {
                Ok(node) => parsed_notes.push(node),
                Err(error) => return Response::Error(error),
            }
        }
        let mut parsed_nullifiers = Vec::with_capacity(nullifiers.len());
        for (index, raw) in nullifiers.iter().enumerate() {
            match node(raw, &format!("nullifier {index}")) {
                Ok(node) => parsed_nullifiers.push(node),
                Err(error) => return Response::Error(error),
            }
        }
        let mut parsed_mints = Vec::with_capacity(mints.len());
        for (index, raw) in mints.iter().enumerate() {
            match bytes(raw, &format!("mint {index}")) {
                Ok(raw) => parsed_mints.push(raw),
                Err(error) => return Response::Error(error),
            }
        }
        let mut parsed_renounces = Vec::with_capacity(renounces.len());
        for (index, raw) in renounces.iter().enumerate() {
            match bytes(raw, &format!("renounce {index}")) {
                Ok(raw) => parsed_renounces.push(raw),
                Err(error) => return Response::Error(error),
            }
        }
        let mut parsed_amm = Vec::with_capacity(amm.len());
        for (index, raw) in amm.iter().enumerate() {
            match bytes(raw, &format!("amm record {index}")) {
                Ok(raw) => parsed_amm.push(raw),
                Err(error) => return Response::Error(error),
            }
        }
        // A draft is never a block this node would reject: run the issuance
        // rule before assembling it. A draft that carries no issuance or AMM
        // record has nothing to check, so it copies neither registry.
        if !parsed_mints.is_empty() || !parsed_renounces.is_empty() {
            let mut assets = self.assets.clone();
            if let Err(error) = apply_mints(&mut assets, &parsed_notes, &parsed_mints) {
                return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error.to_string()));
            }
            if let Err(error) = apply_renounces(&mut assets, &parsed_renounces) {
                return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error.to_string()));
            }
        }
        if !parsed_amm.is_empty() {
            let mut pools = self.amm.clone();
            if let Err(error) = apply_amm(&mut pools, &parsed_amm, &parsed_notes, &parsed_nullifiers)
            {
                return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error));
            }
        }
        match self.chain.ledger().draft_with(
            parsed_notes,
            parsed_nullifiers,
            parsed_mints,
            parsed_renounces,
            parsed_amm,
            self.validator_changes(),
        ) {
            Ok(block) => match self.seal(block) {
                Ok(block) => Response::Drafted {
                    height: block.header.height,
                    block: hex::encode(block.encode()),
                },
                Err(error) => {
                    Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error))
                }
            },
            Err(error) => {
                Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error.to_string()))
            }
        }
    }

    /// Whose turn it is at `height`: validators rotate in sorted order.
    ///
    /// A member produces only in its turn, so two validators never race for the
    /// same height: at the cost that an offline member stalls the chain until
    /// it returns or the set changes. That is the honest limit of a fixed-set
    /// PoA without time in the header.
    fn turn(&self, height: u64) -> Option<[u8; 32]> {
        let validators = self.active_validators();
        if validators.is_empty() {
            return None;
        }
        let index = (height % validators.len() as u64) as usize;
        validators.iter().nth(index).copied()
    }

    /// The set that governs production: the chain's own effective set, else
    /// this node's configured policy while the chain has none (open devnet).
    fn active_validators(&self) -> &BTreeSet<[u8; 32]> {
        let active = self.chain.ledger().active_validators();
        if active.is_empty() {
            &self.producers
        } else {
            active
        }
    }

    /// The chain's effective set with the keys this node holds, or `None`
    /// when it cannot verify that set exactly. Finality then pauses rather
    /// than being decided by a smaller set than the chain's.
    fn active_validator_set(&self) -> Option<ValidatorSet> {
        let active = self.active_validators();
        if active.is_empty() {
            return Some(self.validators.clone());
        }
        // The chain carries every key: a node that has the blocks needs no
        // configuration to verify a rotation (ADR 0021).
        let keys = self.chain.ledger().active_validator_keys()?;
        let set = ValidatorSet::new(keys);
        (set.root() == validators_root(&Blake3Hasher, active)).then_some(set)
    }

    /// The validator changes a block declares: at genesis, the configured set
    /// is written to the chain, so every later block reads consensus state
    /// rather than local configuration.
    fn validator_changes(&self) -> Vec<ValidatorChange> {
        if self.chain.ledger().header().height != 0
            || !self.chain.ledger().validators().is_empty()
        {
            return Vec::new();
        }
        self.validators
            .keys()
            .iter()
            .map(|key| ValidatorChange::Add(key.clone()))
            .collect()
    }

    /// Signs a drafted block when this node holds a producing key, and
    /// refuses to draft on a restricted network without one: an unsealed
    /// block could never be applied.
    fn seal(&self, mut block: Block) -> Result<Block, String> {
        match &self.producer_seed {
            Some(seed) => {
                let key = dsa_verifying_key(seed);
                let commitment = producer_commitment(&key);
                if let Some(turn) = self.turn(block.header.height) {
                    if turn != commitment {
                        return Err(format!(
                            "height {} belongs to another validator",
                            block.header.height
                        ));
                    }
                }
                block.header.producer = commitment;
                block.seal = dsa_sign(seed, &block.header.seal_message(&Blake3Hasher));
                block.producer_key = key;
                Ok(block)
            }
            None if self.producers.is_empty() => Ok(block),
            None => Err("this node follows a restricted network: it has no producer key to seal with".to_owned()),
        }
    }

    fn submit(&mut self, encoded: &str) -> Response {
        let Ok(raw) = hex::decode(encoded) else {
            return Response::Error(RpcError::new(RpcError::PARSE_ERROR, "block is not hex"));
        };
        let block = match Block::decode(&raw) {
            Ok(block) => block,
            Err(err) => {
                return Response::Error(RpcError::new(RpcError::PARSE_ERROR, err.to_string()));
            }
        };
        if let Err(error) = self.check_producer(&block) {
            return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error));
        }
        if let Err(error) = self.check_finality(&block) {
            return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error));
        }
        let id = block.header.id(&Blake3Hasher);
        let block_id = hex::encode(id);
        let height = block.header.height;
        // The durable log stores one chain: a submitted block must extend the
        // canonical tip, never dangle off a side branch.
        if block.header.prev != self.chain.best() {
            return Response::Error(RpcError::new(
                RpcError::BLOCK_REJECTED,
                "the block does not extend the canonical tip",
            ));
        }
        // Registries are applied in place and rolled back on any later
        // failure, together with the chain: memory never runs ahead of the
        // log, so a restart cannot lose an acknowledged block.
        let first = self.chain.ledger().note_count();
        let rollback = match self.apply_rules(&block) {
            Ok(rollback) => rollback,
            Err(error) => {
                return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, error));
            }
        };
        // The log is written first: a block that cannot be persisted never
        // reaches memory. The insert validates before it commits, so a
        // rejected block leaves the chain untouched and nothing needs undoing.
        let observed_at = now_ms();
        if let Some(log) = &mut self.store {
            if let Err(error) = log.append(&block, observed_at) {
                self.rollback(rollback);
                return Response::Error(RpcError::new(RpcError::INTERNAL, error.to_string()));
            }
        }
        let outcome = match self.chain.insert(block.clone()) {
            Ok(Insert::Best { reorg: false, .. }) => None,
            Ok(other) => Some(format!("the block is not a new tip: {other}")),
            Err(error) => Some(error.to_string()),
        };
        if let Some(reason) = outcome {
            self.rollback(rollback);
            if let Some(log) = &mut self.store {
                // Drop the line just written: boot rejects a block that does
                // not extend the chain, so leaving it would brick the next start.
                let _ = log.truncate_last();
            }
            return Response::Error(RpcError::new(RpcError::BLOCK_REJECTED, reason));
        }
        self.index_notes(&block, first);
        self.seen_at.insert(id, Some(observed_at));
        if let Err(error) = self.attest(id, height) {
            return Response::Error(RpcError::new(
                RpcError::INTERNAL,
                format!("the block was applied, but the finalized head was not persisted: {error}"),
            ));
        }
        Response::Submitted { block_id }
    }

    /// Whether a block may extend this chain without contradicting finality.
    ///
    /// Finality outranks fork choice: a block at or below the finalized
    /// height is refused, and so is any block when the chain no longer holds
    /// the finalized one (which a linear node can only reach by corruption).
    fn check_finality(&self, block: &Block) -> Result<(), String> {
        let Some((finalized, height)) = self.finality.finalized() else {
            return Ok(());
        };
        if block.header.height <= height {
            return Err(format!(
                "block {} is at or below the finalized height {height}",
                block.header.height
            ));
        }
        let stored = self.block_at(height).map(|block| block.header.id(&Blake3Hasher));
        if stored != Some(finalized) {
            return Err("this chain does not hold the finalized block".to_owned());
        }
        Ok(())
    }

    /// Attests a block this node just applied, when it holds a validator key.
    fn attest(&mut self, block: [u8; 32], height: u64) -> Result<(), String> {
        let Some(seed) = self.producer_seed else {
            return Ok(());
        };
        if self.validators.is_empty() {
            return Ok(());
        }
        let attestation = Attestation::sign(self.chain.ledger().chain_id(), block, height, &seed);
        self.last_attestation = Some(hex::encode(attestation.encode()));
        self.record_attestation(attestation)
    }

    /// Observes one attestation and persists the finalized head when it
    /// advanced. An attestation for a block this node does not hold at that
    /// height is dropped: finality may only name the chain this node has.
    fn record_attestation(&mut self, attestation: Attestation) -> Result<(), String> {
        if self.validators.is_empty() {
            return Ok(());
        }
        let known = self
            .block_at(attestation.height)
            .is_some_and(|block| block.header.id(&Blake3Hasher) == attestation.block);
        if !known {
            return Ok(());
        }
        let Some(validators) = self.active_validator_set() else {
            return Ok(());
        };
        let Some(certificate) =
            self.finality
                .observe(attestation, &validators, &self.chain.ledger().chain_id())
        else {
            return Ok(());
        };
        self.last_certificate = Some(hex::encode(certificate.encode()));
        let Some((block, height)) = self.finality.finalized() else {
            return Ok(());
        };
        // The tracker's head is the tree's finality too. In a linear node this
        // never moves the tip (the head is always on the canonical branch),
        // but the tree, not the caller, now enforces that.
        // Finalizing a block on the canonical branch never moves the tip, so
        // the expensive log rewrite only runs on a real reorg.
        if self.chain.finalize(block).map_err(|error| error.to_string())? {
            if let Some(log) = &self.store {
                let entries = Self::log_entries_for(&self.chain, &self.seen_at);
                log.rewrite(&entries).map_err(|error| error.to_string())?;
            }
            self.rebuild()?;
        }
        // Nothing below finality can ever be the tip again: drop it so the
        // tree and the arrival map do not grow for the life of the process.
        self.chain.prune_below_finalized();
        self.seen_at.retain(|id, _| self.chain.contains(id));
        match &mut self.finalized_head {
            Some(head) => head.store(block, height).map_err(|error| error.to_string()),
            None => Ok(()),
        }
    }

    /// The genesis this node was configured for: its chain id and validator
    /// set. Two networks sharing a chain id but not an authority differ here.
    pub fn genesis_digest(&self) -> [u8; 32] {
        // Once the chain exists its genesis set is the identity, so two nodes
        // with different key files agree on the network (ADR 0021). Before
        // any block, the configured set is the prospective genesis.
        let from_chain = self
            .chain
            .ledger()
            .genesis_keys()
            .filter(|keys| !keys.is_empty())
            .map(ValidatorSet::new);
        genesis_digest(
            self.chain.ledger().chain_id(),
            &from_chain.unwrap_or_else(|| self.validators.clone()),
        )
    }

    /// Fails unless the configured genesis matches the published digest.
    pub fn check_genesis(&self, expected: [u8; 32]) -> Result<(), String> {
        let actual = self.genesis_digest();
        if actual == expected {
            Ok(())
        } else {
            Err(format!(
                "genesis digest mismatch: this node is {} but the network published {}",
                hex::encode(actual),
                hex::encode(expected)
            ))
        }
    }

    /// The latest attestation this node made, hex-encoded, for peer relay.
    fn witness(&self) -> Response {
        Response::Witness {
            attestation: self.last_attestation.clone(),
        }
    }

    /// The certificate behind the finalized head, hex-encoded, for peer relay.
    fn certificate(&self) -> Response {
        Response::Certificate {
            certificate: self.last_certificate.clone(),
        }
    }

    /// Relays one attestation from the wire. A malformed one is a parameter
    /// error and an unknown block is ignored, so relaying can never panic or
    /// advance finality past the chain this node holds.
    fn attestation(&mut self, raw: &str) -> Response {
        let bytes = match hex::decode(raw) {
            Ok(bytes) => bytes,
            Err(_) => return Response::Error(RpcError::new(-32602, "attestation is not hex")),
        };
        let attestation = match Attestation::decode(&bytes) {
            Ok(attestation) => attestation,
            Err(error) => return Response::Error(RpcError::new(-32602, error.to_string())),
        };
        let height = attestation.height;
        if let Err(error) = self.record_attestation(attestation) {
            return Response::Error(RpcError::new(-32000, error));
        }
        Response::Attested {
            height,
            finalized_height: self.finality.finalized().map(|(_, height)| height),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(
        ledger: &Ledger<Blake3Hasher>,
        notes: Vec<[u8; 32]>,
        nullifiers: Vec<[u8; 32]>,
    ) -> String {
        hex::encode(
            ledger
                .draft(notes, nullifiers, Vec::new(), Vec::new())
                .expect("draft")
                .encode(),
        )
    }

    fn status(node: &mut Node) -> Status {
        match node.handle(Request::Status) {
            Response::Status(status) => status,
            other => panic!("expected status, got {other:?}"),
        }
    }

    fn draft_raw(node: &mut Node) -> String {
        match node.handle(Request::Draft {
            notes: vec![hex::encode([7u8; 32])],
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        }
    }

    fn rejection(node: &mut Node, block: &str) -> String {
        match node.handle(Request::Submit {
            block: block.to_owned(),
        }) {
            Response::Error(error) => error.message,
            other => panic!("expected a rejection, got {other:?}"),
        }
    }

    #[test]
    fn the_attestation_set_follows_the_chain_and_pauses_without_keys() {
        let seed = [3u8; 32];
        let key = dsa_verifying_key(&seed);
        let other_key = dsa_verifying_key(&[4u8; 32]);
        let other = producer_commitment(&other_key);
        let mut node = Node::new();
        node.set_producers(vec![key.clone()]);
        node.set_producer_seed(Some(seed));
        // The genesis block declares the configured set: it is the base.
        let genesis = draft_raw(&mut node);
        assert!(matches!(
            node.handle(Request::Submit { block: genesis }),
            Response::Submitted { .. }
        ));
        assert!(node.active_validator_set().is_some());

        // A rotation is committed at once but delayed: the old set still
        // decides, and this node holds its keys.
        let block = node
            .chain
            .ledger()
            .draft_with(vec![], vec![], vec![], vec![], vec![], vec![ValidatorChange::Add(other_key.clone())])
            .expect("draft");
        node.chain.insert(block).expect("apply");
        assert!(!node.active_validators().contains(&other));
        assert!(node.active_validator_set().is_some());

        // Once the delay passes the new member decides authority, and the
        // key it declared on chain is what this node verifies with: the
        // rotation needed no out-of-band configuration (ADR 0021).
        for _ in 0..drypt_ledger::VALIDATOR_DELAY {
            let block = node
                .chain
                .ledger()
                .draft(vec![], vec![], vec![], vec![])
                .expect("draft");
            node.chain.insert(block).expect("apply");
        }
        assert!(node.active_validators().contains(&other));
        let set = node.active_validator_set().expect("the chain carries every key");
        assert!(set.keys().contains(&other_key));
    }

    #[test]
    fn finality_pauses_when_a_validator_on_chain_has_no_key() {
        let key = dsa_verifying_key(&[3u8; 32]);
        let mut node = Node::new();
        // A genesis ceremony names a validator in the header, but no block
        // ever declared its key (a chain from before ADR 0021): the node must
        // pause rather than verify against a set it cannot rebuild.
        let chain = node.chain.ledger().chain_id();
        node.chain = Chain::from_ledger(Ledger::with_genesis(
            Blake3Hasher,
            chain,
            BTreeSet::from([producer_commitment(&key)]),
        ));
        node.set_producers(vec![key]);
        node.set_producer_seed(Some([3u8; 32]));
        assert!(
            node.active_validator_set().is_none(),
            "a missing key pauses finality"
        );
    }

    #[test]
    fn a_reopen_rebuilds_validator_keys_from_the_chain() {
        let dir = data_dir("reopen-keys");
        let seed = [5u8; 32];
        let key = dsa_verifying_key(&seed);
        let commitment = producer_commitment(&key);
        {
            let mut node = Node::open(&dir).expect("open");
            node.set_producers(vec![key.clone()]);
            node.set_producer_seed(Some(seed));
            let genesis = draft_raw(&mut node);
            assert!(matches!(
                node.handle(Request::Submit { block: genesis }),
                Response::Submitted { .. }
            ));
            assert_eq!(node.ledger().validator_key(&commitment), Some(key.as_slice()));
        }
        // Keys are not stored beside the chain: replay derives them again.
        let node = Node::open(&dir).expect("reopen");
        assert_eq!(
            node.ledger().validator_key(&commitment),
            Some(key.as_slice()),
            "a replay reproduces the key the genesis block declared"
        );
        assert_eq!(node.ledger().active_validator_keys(), Some(vec![key]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_genesis_digest_comes_from_the_chain_not_the_key_file() {
        let dir = data_dir("genesis-digest");
        let first = dsa_verifying_key(&[1u8; 32]);
        let second = dsa_verifying_key(&[2u8; 32]);
        // Turns follow commitment order and height 1 is the larger one's.
        let seed = if producer_commitment(&first) > producer_commitment(&second) {
            [1u8; 32]
        } else {
            [2u8; 32]
        };
        let from_chain = {
            let mut node = Node::open(&dir).expect("open");
            node.set_producers(vec![first.clone(), second.clone()]);
            node.set_producer_seed(Some(seed));
            let genesis = draft_raw(&mut node);
            assert!(matches!(
                node.handle(Request::Submit { block: genesis }),
                Response::Submitted { .. }
            ));
            node.genesis_digest()
        };

        // The same chain opened with a different key file: its identity is
        // the genesis set on chain, so the digest does not move (ADR 0021).
        let mut narrow = Node::open(&dir).expect("reopen");
        narrow.set_producers(vec![first.clone()]);
        assert_eq!(narrow.genesis_digest(), from_chain);

        // Before any block the configured set is only the prospective
        // genesis, so two key files disagree until the chain settles it.
        let mut one = Node::new();
        one.set_producers(vec![first.clone()]);
        let mut two = Node::new();
        two.set_producers(vec![first, second]);
        assert_ne!(one.genesis_digest(), two.genesis_digest());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_restricted_network_only_accepts_sealed_blocks() {
        let seed = [3u8; 32];
        let key = dsa_verifying_key(&seed);

        // A node with the validator set but no key cannot produce at all.
        let mut follower = Node::new();
        follower.set_producers(vec![key.clone()]);
        assert!(matches!(
            follower.handle(Request::Draft {
                notes: Vec::new(),
                nullifiers: Vec::new(),
                mints: Vec::new(),
                renounces: Vec::new(),
                amm: Vec::new(),
            }),
            Response::Error(_)
        ));

        // An unsealed block is refused.
        let mut open = Node::new();
        let unsealed = draft_raw(&mut open);
        let mut restricted = Node::new();
        restricted.set_producers(vec![key.clone()]);
        assert!(rejection(&mut restricted, &unsealed).contains("not sealed"));

        // A seal from a key outside the set is refused.
        let mut stranger = Node::new();
        stranger.set_producer_seed(Some([9u8; 32]));
        let foreign = draft_raw(&mut stranger);
        let mut restricted = Node::new();
        restricted.set_producers(vec![key.clone()]);
        assert!(rejection(&mut restricted, &foreign).contains("known validator"));

        // The sequencer's own block is accepted, and a tampered seal is not.
        let mut sequencer = Node::new();
        sequencer.set_producers(vec![key.clone()]);
        sequencer.set_producer_seed(Some(seed));
        let sealed = draft_raw(&mut sequencer);
        assert!(matches!(
            restricted.handle(Request::Submit {
                block: sealed.clone()
            }),
            Response::Submitted { .. }
        ));

        let mut tampered = sealed.into_bytes();
        let last = tampered.len() - 1;
        tampered[last] = if tampered[last] == b'0' { b'1' } else { b'0' };
        let tampered = String::from_utf8(tampered).expect("hex stays utf-8");
        let mut restricted = Node::new();
        restricted.set_producers(vec![key]);
        assert!(rejection(&mut restricted, &tampered).contains("seal"));
    }

    #[test]
    fn validators_produce_in_rotation() {
        let first = dsa_verifying_key(&[1u8; 32]);
        let second = dsa_verifying_key(&[2u8; 32]);
        let set = vec![first.clone(), second.clone()];
        // Turns follow the sorted commitments: the smaller one produces even
        // heights (height % 2 == 0), the larger one odd heights. Sort by
        // commitment, not by key bytes, since that is the order the turn uses.
        let mut sorted = set.clone();
        sorted.sort_by_key(|key| producer_commitment(key));
        let (low_seed, high_seed) = if first == sorted[0] {
            ([1u8; 32], [2u8; 32])
        } else {
            ([2u8; 32], [1u8; 32])
        };

        let mut low = Node::new();
        low.set_producers(set.clone());
        low.set_producer_seed(Some(low_seed));
        let mut high = Node::new();
        high.set_producers(set.clone());
        high.set_producer_seed(Some(high_seed));

        // Height 1 is the larger commitment's turn.
        let short = low.handle(Request::Draft {
            notes: Vec::new(),
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        });
        assert!(matches!(short, Response::Error(_)), "got {short:?}");
        let first_block = draft_raw(&mut high);
        for node in [&mut high, &mut low] {
            assert!(matches!(
                node.handle(Request::Submit {
                    block: first_block.clone()
                }),
                Response::Submitted { .. }
            ));
        }

        // Height 2 is the smaller one's, and the larger one now refuses.
        let short = high.handle(Request::Draft {
            notes: Vec::new(),
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        });
        assert!(matches!(short, Response::Error(_)), "got {short:?}");
        let _ = draft_raw(&mut low);
    }

    #[test]
    fn fresh_node_reports_genesis() {
        let mut node = Node::new();
        let status = status(&mut node);
        assert_eq!(status.protocol, PROTOCOL_VERSION);
        assert_eq!(status.height, 0);
        assert_eq!(status.notes, 0);
        assert_eq!(status.tip, hex::encode(node.ledger().tip()));
    }

    #[test]
    fn submitted_block_advances_the_chain_and_index() {
        let mut node = Node::new();
        let side = Ledger::new(Blake3Hasher);
        let note = [7u8; 32];
        let raw = draft(&side, vec![note], Vec::new());
        match node.handle(Request::Submit { block: raw }) {
            Response::Submitted { block_id } => assert_eq!(block_id.len(), 64),
            other => panic!("expected submission, got {other:?}"),
        }
        let status = status(&mut node);
        assert_eq!(status.height, 1);
        assert_eq!(status.notes, 1);
        assert_eq!(status.notes_root, hex::encode(node.ledger().notes_root()));
        match node.handle(Request::Note {
            commitment: hex::encode(note),
        }) {
            Response::Note(Some(view)) => {
                assert_eq!(view.index, 0);
                assert_eq!(view.commitment, hex::encode(note));
            }
            other => panic!("expected note, got {other:?}"),
        }
    }

    #[test]
    fn blocks_are_browsable_and_nullifiers_are_tracked() {
        let mut node = Node::new();
        let note = [7u8; 32];
        let nullifier = [8u8; 32];
        let raw = match node.handle(Request::Draft {
            notes: vec![hex::encode(note)],
            nullifiers: vec![hex::encode(nullifier)],
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        };
        let _ = node.handle(Request::Submit { block: raw });

        match node.handle(Request::Block { height: 1 }) {
            Response::Block(Some(view)) => {
                assert_eq!(view.height, 1);
                assert_eq!(view.id.len(), 64);
                assert_eq!(view.notes, vec![hex::encode(note)]);
                assert_eq!(view.nullifiers, vec![hex::encode(nullifier)]);
                // The encoded block relays: it decodes back to the same id.
                let raw = hex::decode(&view.encoded).expect("encoded is hex");
                let decoded = Block::decode(&raw).expect("encoded block decodes");
                assert_eq!(hex::encode(decoded.header.id(&Blake3Hasher)), view.id);
            }
            other => panic!("expected block, got {other:?}"),
        }
        // Genesis has no block and the tip is the last height.
        assert_eq!(
            node.handle(Request::Block { height: 0 }),
            Response::Block(None)
        );
        assert_eq!(
            node.handle(Request::Block { height: 2 }),
            Response::Block(None)
        );

        match node.handle(Request::Blocks {
            from: 0,
            count: 10,
        }) {
            Response::Blocks(window) => {
                assert_eq!(window.from, 1, "from is clamped to the first height");
                assert_eq!(window.tip, 1);
                assert_eq!(window.blocks.len(), 1);
                assert_eq!(window.blocks[0].height, 1);
                assert_eq!(window.blocks[0].notes, 1);
                assert_eq!(window.blocks[0].nullifiers, 1);
                assert!(
                    window.blocks[0].observed_at.is_some(),
                    "an applied block records when this node saw it"
                );
            }
            other => panic!("expected blocks, got {other:?}"),
        }
        assert_eq!(
            node.handle(Request::Blocks {
                from: 2,
                count: 10,
            }),
            Response::Blocks(BlockWindow {
                from: 2,
                tip: 1,
                blocks: Vec::new(),
            })
        );
        match node.handle(Request::Blocks {
            from: 1,
            count: 0,
        }) {
            Response::Blocks(window) => assert!(window.blocks.is_empty()),
            other => panic!("expected blocks, got {other:?}"),
        }

        match node.handle(Request::Nullifier {
            nullifier: hex::encode(nullifier),
        }) {
            Response::Nullifier(view) => {
                assert!(view.spent);
                assert_eq!(view.nullifier, hex::encode(nullifier));
            }
            other => panic!("expected nullifier, got {other:?}"),
        }
        assert_eq!(
            node.handle(Request::Nullifier {
                nullifier: hex::encode([1u8; 32]),
            }),
            Response::Nullifier(NullifierView {
                nullifier: hex::encode([1u8; 32]),
                spent: false,
            })
        );
        match node.handle(Request::Nullifier {
            nullifier: "zz".into(),
        }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
            other => panic!("expected parse error, got {other:?}"),
        }
    }

    #[test]
    fn replay_is_rejected_and_state_unchanged() {
        let mut node = Node::new();
        let side = Ledger::new(Blake3Hasher);
        let raw = draft(&side, vec![[1u8; 32]], Vec::new());
        let _ = node.handle(Request::Submit { block: raw.clone() });
        match node.handle(Request::Submit { block: raw }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::BLOCK_REJECTED),
            other => panic!("expected rejection, got {other:?}"),
        }
        assert_eq!(status(&mut node).height, 1);
    }

    #[test]
    fn malformed_input_is_a_parse_error() {
        let mut node = Node::new();
        match node.handle(Request::Submit { block: "zz".into() }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
            other => panic!("expected parse error, got {other:?}"),
        }
        match node.handle(Request::Note {
            commitment: "abc".into(),
        }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
            other => panic!("expected parse error, got {other:?}"),
        }
    }

    #[test]
    fn json_facade_speaks_the_contract() {
        let mut node = Node::new();
        assert!(
            node.handle_json(r#"{"method":"status"}"#)
                .contains("\"protocol\":\"drypt/0\"")
        );
        assert!(node.handle_json("{").contains("-32700"));
    }

    #[test]
    fn unknown_note_is_none() {
        let mut node = Node::new();
        assert_eq!(
            node.handle(Request::Note {
                commitment: hex::encode([9u8; 32]),
            }),
            Response::Note(None)
        );
    }

    #[test]
    fn assets_speak_the_contract() {
        let mut node = Node::new();
        match node.handle(Request::Assets) {
            Response::Assets(list) => {
                assert_eq!(list.len(), 1);
                assert_eq!(list[0].id, hex::encode([0u8; 32]));
                assert_eq!(list[0].symbol, "drypt");
                assert_eq!(list[0].minted, "0");
            }
            other => panic!("expected assets, got {other:?}"),
        }

        let descriptor = drypt_asset::Descriptor::new("Solar", "SOLR", 6).expect("descriptor");
        let id = node.assets_mut().register(descriptor).expect("register");
        node.assets_mut().mint(id, 7).expect("mint");
        match node.handle(Request::Asset { id: hex::encode(id) }) {
            Response::Asset(Some(view)) => {
                assert_eq!(view.symbol, "SOLR");
                assert_eq!(view.decimals, 6);
                assert_eq!(view.minted, "7");
            }
            other => panic!("expected asset, got {other:?}"),
        }

        assert_eq!(
            node.handle(Request::Asset {
                id: hex::encode([9u8; 32]),
            }),
            Response::Asset(None)
        );
        match node.handle(Request::Asset { id: "zz".into() }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
            other => panic!("expected parse error, got {other:?}"),
        }
    }

    #[test]
    fn draft_is_the_block_the_ledger_would_build_and_submits() {
        let mut node = Node::new();
        let note = [7u8; 32];
        let nullifier = [8u8; 32];
        let raw = match node.handle(Request::Draft {
            notes: vec![hex::encode(note)],
            nullifiers: vec![hex::encode(nullifier)],
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        }) {
            Response::Drafted { block, height } => {
                assert_eq!(height, 1);
                block
            }
            other => panic!("expected draft, got {other:?}"),
        };
        let expected = hex::encode(
            Ledger::new(Blake3Hasher)
                .draft(vec![note], vec![nullifier], Vec::new(), Vec::new())
                .expect("draft")
                .encode(),
        );
        assert_eq!(raw, expected);

        match node.handle(Request::Submit { block: raw }) {
            Response::Submitted { block_id } => assert_eq!(block_id.len(), 64),
            other => panic!("expected submission, got {other:?}"),
        }
        let status = status(&mut node);
        assert_eq!(status.height, 1);
        assert_eq!(status.notes, 1);

        // The nullifier is spent now, so drafting it again is refused.
        match node.handle(Request::Draft {
            notes: Vec::new(),
            nullifiers: vec![hex::encode(nullifier)],
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        }) {
            Response::Error(err) => assert_eq!(err.code, RpcError::BLOCK_REJECTED),
            other => panic!("expected rejection, got {other:?}"),
        }
    }

    #[test]
    fn draft_rejects_malformed_nodes() {
        let mut node = Node::new();
        for (notes, nullifiers) in [
            (vec!["zz".to_owned()], Vec::new()),
            (Vec::new(), vec!["00".to_owned()]),
        ] {
            match node.handle(Request::Draft {
                notes,
                nullifiers,
                mints: Vec::new(),
                renounces: Vec::new(),
                amm: Vec::new(),
            }) {
                Response::Error(err) => assert_eq!(err.code, RpcError::PARSE_ERROR),
                other => panic!("expected parse error, got {other:?}"),
            }
        }
    }

    /// A fresh data directory per test (tests run in parallel).
    fn data_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("drypt-node-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_durable_node_reopens_with_its_chain_and_index() {
        let dir = data_dir("reopen");
        let note_a = [11u8; 32];
        let note_b = [12u8; 32];
        let stored_times = {
            let mut node = Node::open(&dir).expect("open");
            let side = Ledger::new(Blake3Hasher);
            let first = draft(&side, vec![note_a], Vec::new());
            assert!(matches!(
                node.handle(Request::Submit { block: first }),
                Response::Submitted { .. }
            ));
            let second = draft(node.ledger(), vec![note_b], Vec::new());
            assert!(matches!(
                node.handle(Request::Submit { block: second }),
                Response::Submitted { .. }
            ));
            match node.handle(Request::Blocks { from: 1, count: 10 }) {
                Response::Blocks(window) => {
                    let times: Vec<_> = window.blocks.iter().map(|head| head.observed_at).collect();
                    assert!(times.iter().all(Option::is_some), "every block is timed");
                    times
                }
                other => panic!("expected blocks, got {other:?}"),
            }
        };
        {
            let mut node = Node::open(&dir).expect("reopen");
            // Arrival times are node metadata persisted beside the chain, so a
            // replay reproduces exactly the times the first run recorded.
            match node.handle(Request::Blocks { from: 1, count: 10 }) {
                Response::Blocks(window) => {
                    let times: Vec<_> = window.blocks.iter().map(|head| head.observed_at).collect();
                    assert_eq!(times, stored_times, "observed-at survives a reopen");
                }
                other => panic!("expected blocks, got {other:?}"),
            }
            let status = status(&mut node);
            assert_eq!(status.height, 2);
            assert_eq!(status.notes, 2);
            assert_eq!(status.tip, hex::encode(node.ledger().tip()));
            // The commitment index is rebuilt from the log, not just the MMR.
            match node.handle(Request::Note {
                commitment: hex::encode(note_b),
            }) {
                Response::Note(Some(view)) => assert_eq!(view.index, 1),
                other => panic!("expected note, got {other:?}"),
            }
            // The browsable chain is rebuilt from the log too.
            match node.handle(Request::Block { height: 2 }) {
                Response::Block(Some(view)) => {
                    assert_eq!(view.height, 2);
                    assert_eq!(view.notes, vec![hex::encode(note_b)]);
                }
                other => panic!("expected block, got {other:?}"),
            }
            // A reopened log keeps appending after its last block.
            let next = draft(node.ledger(), vec![[13u8; 32]], Vec::new());
            assert!(matches!(
                node.handle(Request::Submit { block: next }),
                Response::Submitted { .. }
            ));
        }
        assert_eq!(Node::open(&dir).expect("third open").ledger().header().height, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_torn_tail_is_dropped_and_the_log_keeps_working() {
        use std::io::Write;

        let dir = data_dir("torn");
        {
            let mut node = Node::open(&dir).expect("open");
            let side = Ledger::new(Blake3Hasher);
            let raw = draft(&side, vec![[21u8; 32]], Vec::new());
            let _ = node.handle(Request::Submit { block: raw });
        }
        let path = dir.join(BLOCKS_FILE);
        let good_len = std::fs::metadata(&path).expect("metadata").len();
        // A crash mid-append leaves a partial line with no newline.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open log")
            .write_all(b"deadbeef")
            .expect("torn write");
        {
            let mut node = Node::open(&dir).expect("reopen");
            assert_eq!(status(&mut node).height, 1);
            assert_eq!(
                std::fs::metadata(&path).expect("metadata").len(),
                good_len,
                "the torn tail is truncated"
            );
            let next = draft(node.ledger(), vec![[22u8; 32]], Vec::new());
            assert!(matches!(
                node.handle(Request::Submit { block: next }),
                Response::Submitted { .. }
            ));
        }
        assert_eq!(Node::open(&dir).expect("third open").ledger().header().height, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_legacy_log_line_replays_without_a_time() {
        let dir = data_dir("legacy");
        std::fs::create_dir_all(&dir).expect("create data dir");
        let side = Ledger::new(Blake3Hasher);
        let raw = draft(&side, vec![[31u8; 32]], Vec::new());
        let encoded = hex::encode(Block::decode(&hex::decode(&raw).expect("hex")).expect("block").encode());
        // The format before arrival times were recorded: bare hex, no prefix.
        std::fs::write(dir.join(BLOCKS_FILE), format!("{encoded}\n")).expect("write legacy log");

        let mut node = Node::open(&dir).expect("a legacy line still opens");
        assert_eq!(status(&mut node).height, 1);
        match node.handle(Request::Blocks { from: 1, count: 1 }) {
            Response::Blocks(window) => {
                assert_eq!(window.blocks.len(), 1);
                assert_eq!(
                    window.blocks[0].observed_at, None,
                    "a legacy line carries no time and none is invented"
                );
            }
            other => panic!("expected blocks, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_middle_line_is_reported_not_skipped() {
        let dir = data_dir("corrupt");
        {
            let mut node = Node::open(&dir).expect("open");
            let side = Ledger::new(Blake3Hasher);
            let first = draft(&side, vec![[31u8; 32]], Vec::new());
            let _ = node.handle(Request::Submit { block: first });
            let second = draft(node.ledger(), vec![[32u8; 32]], Vec::new());
            let _ = node.handle(Request::Submit { block: second });
        }
        let path = dir.join(BLOCKS_FILE);
        let text = std::fs::read_to_string(&path).expect("read");
        let mut lines: Vec<&str> = text.lines().collect();
        lines[0] = "not hex at all";
        std::fs::write(&path, lines.join("\n") + "\n").expect("write");
        match Node::open(&dir) {
            Err(StoreError::Corrupt { line, .. }) => assert_eq!(line, 1),
            other => panic!("expected corruption, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rejected_block_is_never_persisted() {
        let dir = data_dir("rejected");
        {
            let mut node = Node::open(&dir).expect("open");
            let side = Ledger::new(Blake3Hasher);
            let raw = draft(&side, vec![[41u8; 32]], Vec::new());
            let _ = node.handle(Request::Submit { block: raw.clone() });
            match node.handle(Request::Submit { block: raw }) {
                Response::Error(err) => assert_eq!(err.code, RpcError::BLOCK_REJECTED),
                other => panic!("expected rejection, got {other:?}"),
            }
        }
        assert_eq!(Node::open(&dir).expect("reopen").ledger().header().height, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stored_block_that_no_longer_applies_is_corruption() {
        let dir = data_dir("replay");
        // Well-formed but on a foreign chain: it decodes, then fails to apply.
        let side = Ledger::new(Blake3Hasher);
        let mut tampered = side
            .draft(vec![[51u8; 32]], Vec::new(), Vec::new(), Vec::new())
            .expect("draft");
        tampered.header.prev = [9u8; 32];
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(
            dir.join(BLOCKS_FILE),
            format!("{}\n", hex::encode(tampered.encode())),
        )
        .expect("write");
        match Node::open(&dir) {
            Err(StoreError::Corrupt { line, reason, .. }) => {
                assert_eq!(line, 1);
                assert!(reason.contains("parent"), "{reason}");
            }
            other => panic!("expected replay corruption, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn issued(seed: &[u8; 32]) -> drypt_asset::Descriptor {
        drypt_asset::Descriptor::issued(
            "Solar",
            "SOLR",
            6,
            drypt_asset::issuer_key(&drypt_crypto::dsa_verifying_key(seed)),
        )
        .expect("descriptor")
    }

    fn draft_mint(node: &mut Node, mint: &Mint) -> String {
        match node.handle(Request::Draft {
            notes: vec![hex::encode(mint.commitment)],
            nullifiers: Vec::new(),
            mints: vec![hex::encode(mint.encode())],
            renounces: Vec::new(),
            amm: Vec::new(),
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        }
    }

    #[test]
    fn issuance_is_consensus_state_and_survives_reopening() {
        let dir = data_dir("issuance");
        let seed = [3u8; 32];
        let descriptor = issued(&seed);
        let mint = Mint::authorize(&seed, descriptor.clone(), 250, [11u8; 32]);

        let mut node = Node::open(&dir).expect("open");
        let raw = draft_mint(&mut node, &mint);
        match node.handle(Request::Submit { block: raw }) {
            Response::Submitted { .. } => {}
            other => panic!("expected submission, got {other:?}"),
        }
        let id = descriptor.id();
        assert_eq!(node.assets().get(&id).expect("asset").minted, 250);
        match node.handle(Request::Assets) {
            Response::Assets(list) => {
                let view = list.iter().find(|view| view.id == hex::encode(id)).expect("listed");
                assert_eq!(
                    view.policy,
                    vec![hex::encode(descriptor.policy.expect("policy").keys()[0])]
                );
                assert_eq!(view.threshold, 1);
                assert_eq!(view.cap, None);
                assert_eq!(view.remaining, None);
            }
            other => panic!("expected assets, got {other:?}"),
        }
        // The supply history is derived from the same block that set the total.
        match node.handle(Request::Series) {
            Response::Series(series) => {
                let entry = series
                    .iter()
                    .find(|entry| entry.id == hex::encode(id))
                    .expect("the minted asset has a series");
                assert_eq!(entry.symbol, descriptor.symbol);
                assert_eq!(entry.decimals, descriptor.decimals);
                assert_eq!(entry.points.first().map(|point| point.minted.as_str()), Some("0"));
                assert!(
                    entry.points.first().and_then(|point| point.observed_at).is_some(),
                    "the zero point is placed at the first block this node saw"
                );
                assert!(
                    series
                        .iter()
                        .all(|entry| entry.id != hex::encode(drypt_asset::NATIVE_ASSET)),
                    "the native faucet total is sandbox state, not a chain series"
                );
                let last = entry.points.last().expect("a series has a last point");
                assert_eq!(last.minted, "250");
                assert_eq!(last.height, 1);
                assert!(last.observed_at.is_some(), "the mint's block is timed");
            }
            other => panic!("expected series, got {other:?}"),
        }

        // A restart re-derives the total from the block log alone.
        let mut reopened = Node::open(&dir).expect("reopen");
        assert_eq!(reopened.assets().get(&id).expect("asset").minted, 250);

        // Reset drops sandbox state but cannot un-mint.
        reopened.reset_assets();
        assert_eq!(reopened.assets().get(&id).expect("asset").minted, 250);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_forged_mint_is_rejected_and_changes_nothing() {
        let mut node = Node::new();
        let seed = [3u8; 32];
        let descriptor = issued(&seed);
        let good = Mint::authorize(&seed, descriptor.clone(), 10, [1u8; 32]);
        let raw = draft_mint(&mut node, &good);
        let _ = node.handle(Request::Submit { block: raw });

        // The same asset id, signed by a key that is not its issuer.
        let forged = Mint::authorize(&[9u8; 32], descriptor.clone(), 10, [2u8; 32]);
        let forged_block = node
            .ledger()
            .draft(vec![forged.commitment], Vec::new(), vec![forged.encode()], Vec::new())
            .expect("draft");
        match node.handle(Request::Submit {
            block: hex::encode(forged_block.encode()),
        }) {
            Response::Error(error) => assert_eq!(error.code, RpcError::BLOCK_REJECTED),
            other => panic!("expected rejection, got {other:?}"),
        }
        assert_eq!(node.assets().get(&descriptor.id()).expect("asset").minted, 10);
        assert_eq!(node.ledger().header().height, 1);
    }

    #[test]
    fn a_mint_must_back_a_note_in_its_block() {
        let mut node = Node::new();
        let seed = [3u8; 32];
        let mint = Mint::authorize(&seed, issued(&seed), 5, [4u8; 32]);
        let block = node
            .ledger()
            .draft(Vec::new(), Vec::new(), vec![mint.encode()], Vec::new())
            .expect("draft");
        match node.handle(Request::Submit {
            block: hex::encode(block.encode()),
        }) {
            Response::Error(error) => {
                assert!(error.message.contains("not created by this block"), "{error:?}")
            }
            other => panic!("expected rejection, got {other:?}"),
        }
        assert_eq!(node.ledger().header().height, 0);
    }

    #[test]
    fn one_authorisation_mints_once_on_the_chain() {
        let mut node = Node::new();
        let seed = [3u8; 32];
        let mint = Mint::authorize(&seed, issued(&seed), 5, [4u8; 32]);
        let raw = draft_mint(&mut node, &mint);
        let _ = node.handle(Request::Submit { block: raw });

        let again = node
            .ledger()
            .draft(vec![mint.commitment], Vec::new(), vec![mint.encode()], Vec::new())
            .expect("draft");
        match node.handle(Request::Submit {
            block: hex::encode(again.encode()),
        }) {
            Response::Error(error) => assert_eq!(error.code, RpcError::BLOCK_REJECTED),
            other => panic!("expected rejection, got {other:?}"),
        }
        assert_eq!(node.assets().get(&mint.descriptor.id()).expect("asset").minted, 5);
        assert_eq!(node.ledger().header().height, 1);
    }

    #[test]
    fn a_validator_attests_what_it_applies_and_finality_survives_a_restart() {
        let dir = data_dir("finality");
        let seed = [3u8; 32];
        let key = dsa_verifying_key(&seed);

        let mut node = Node::open(&dir).expect("open");
        node.set_producers(vec![key.clone()]);
        node.set_producer_seed(Some(seed));
        let sealed = draft_raw(&mut node);
        assert!(matches!(
            node.handle(Request::Submit { block: sealed.clone() }),
            Response::Submitted { .. }
        ));
        let head = status(&mut node);
        assert_eq!(head.finalized_height, Some(1));
        let id = hex::encode(node.block_at(1).expect("block 1").header.id(&Blake3Hasher));
        assert_eq!(head.finalized_block.as_deref(), Some(id.as_str()));

        // The same block again is refused by finality, before the ledger sees it.
        match node.handle(Request::Submit { block: sealed }) {
            Response::Error(error) => {
                assert_eq!(error.code, RpcError::BLOCK_REJECTED);
                assert!(error.message.contains("finalized height"), "{error:?}");
            }
            other => panic!("expected a finality rejection, got {other:?}"),
        }

        // The head is durable: a restart restores it before any key is set.
        drop(node);
        let mut reopened = Node::open(&dir).expect("reopen");
        assert_eq!(status(&mut reopened).finalized_height, Some(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Drafts one block carrying `note`, the test's way to make branches differ.
    fn draft_note(node: &mut Node, note: u8) -> String {
        match node.handle(Request::Draft {
            notes: vec![hex::encode([note; 32])],
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: Vec::new(),
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        }
    }

    fn submit_ok(node: &mut Node, block: &str) {
        assert!(matches!(
            node.handle(Request::Submit {
                block: block.to_owned()
            }),
            Response::Submitted { .. }
        ));
    }

    fn ids(blocks: &[Block]) -> Vec<[u8; 32]> {
        blocks
            .iter()
            .map(|block| block.header.id(&Blake3Hasher))
            .collect()
    }

    #[test]
    fn a_longer_branch_reorgs_and_the_log_is_rewritten() {
        let dir = data_dir("reorg");
        let mut held = Node::open(&dir).expect("open");
        for note in [1u8, 2] {
            let block = draft_note(&mut held, note);
            submit_ok(&mut held, &block);
        }

        // A competing branch from genesis, one block longer.
        let mut branch = Node::new();
        for note in [11u8, 12, 13] {
            let block = draft_note(&mut branch, note);
            submit_ok(&mut branch, &block);
        }
        let longer = branch.blocks_from(1, 10);
        assert_eq!(held.reorg(&longer).expect("reorg"), 3);
        assert_eq!(held.height(), 3);
        assert_eq!(ids(&held.blocks_from(1, 10)), ids(&longer));

        // The durable log was rewritten: a restart sees the branch, not the
        // old chain.
        drop(held);
        let reopened = Node::open(&dir).expect("reopen");
        assert_eq!(reopened.height(), 3);
        assert_eq!(ids(&reopened.blocks_from(1, 10)), ids(&longer));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reorg_never_orphans_the_finalized_head() {
        let seed = [3u8; 32];
        let key = dsa_verifying_key(&seed);
        let mut node = Node::new();
        node.set_producers(vec![key]);
        node.set_producer_seed(Some(seed));
        let block = draft_raw(&mut node);
        submit_ok(&mut node, &block);
        assert_eq!(status(&mut node).finalized_height, Some(1));

        // A branch that disagrees at height 1 forks below the finalized head.
        let mut branch = Node::new();
        for note in [21u8, 22] {
            let block = draft_note(&mut branch, note);
            submit_ok(&mut branch, &block);
        }
        let error = node.reorg(&branch.blocks_from(1, 10)).unwrap_err();
        assert!(error.contains("below the finalized height"), "{error}");

        // A branch that is not longer is refused too, even one that is this
        // very chain: reorg only ever replaces a tip, never truncates.
        let same = node.blocks_from(1, 10);
        assert!(node.reorg(&same).unwrap_err().contains("not longer"));
        // And an empty branch forks at height 0, which finality refuses first.
        assert!(node.reorg(&[]).unwrap_err().contains("finalized"));
    }

    use drypt_amm::{Pair, PoolKey, PoolOp};

    /// One unit in the AMM's fixed-point scale.
    const WAD: u128 = 1_000_000_000_000_000_000;

    fn amm_key() -> PoolKey {
        PoolKey::sole(Pair::new(drypt_asset::NATIVE_ASSET, [7u8; 32]).expect("distinct"))
    }

    /// The records a genesis pool plus one buy would carry, with the notes and
    /// nullifiers the rule derives for them.
    fn amm_records() -> (Vec<String>, Vec<String>, Vec<String>, AmmState) {
        let open = PoolOp::open(amm_key(), 10 * WAD, 100 * WAD);
        let swap = PoolOp::Swap {
            key: amm_key(),
            side: Side::A,
            amount_in: WAD,
            min_out: 0,
        };
        let mut model = AmmState::new();
        let opened = model.apply_op(&open).expect("open");
        let swapped = model.apply_op(&swap).expect("swap");
        let notes = opened
            .created
            .iter()
            .chain(swapped.created.iter())
            .map(hex::encode)
            .collect();
        let nullifiers = swapped.spent.iter().map(hex::encode).collect();
        (
            vec![hex::encode(open.encode()), hex::encode(swap.encode())],
            notes,
            nullifiers,
            model,
        )
    }

    #[test]
    fn amm_pools_are_chain_state_and_replay_from_the_log() {
        let dir = data_dir("amm");
        let (records, notes, nullifiers, model) = amm_records();
        {
            let mut node = Node::open(&dir).expect("open");
            let block = match node.handle(Request::Draft {
                notes,
                nullifiers,
                mints: Vec::new(),
                renounces: Vec::new(),
                amm: records.clone(),
            }) {
                Response::Drafted { block, .. } => block,
                other => panic!("expected draft, got {other:?}"),
            };
            assert!(matches!(
                node.handle(Request::Submit { block }),
                Response::Submitted { .. }
            ));
            let pools = match node.handle(Request::Pools) {
                Response::Pools(pools) => pools,
                other => panic!("expected pools, got {other:?}"),
            };
            assert_eq!(pools.len(), 1);
            let pool = model.get(&amm_key()).expect("pool");
            assert_eq!(pools[0].reserve_a, pool.total(Side::A).to_string());
            assert_eq!(pools[0].reserve_b, pool.total(Side::B).to_string());
            assert_eq!(pools[0].key, hex::encode(pool.program().id()));
        }
        // The pool is consensus state: a restart replays it from the log, and
        // the same records yield exactly the same reserves.
        let mut reopened = Node::open(&dir).expect("reopen");
        let pools = match reopened.handle(Request::Pools) {
            Response::Pools(pools) => pools,
            other => panic!("expected pools, got {other:?}"),
        };
        assert_eq!(pools.len(), 1);
        assert_eq!(pools[0].reserve_a, model.get(&amm_key()).expect("pool").total(Side::A).to_string());
        // And the chain now refuses a second genesis for the same pair.
        let again = match reopened.handle(Request::Draft {
            notes: Vec::new(),
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: vec![hex::encode(PoolOp::open(amm_key(), 1, 1).encode())],
        }) {
            Response::Error(error) => error.message,
            other => panic!("expected a rejection, got {other:?}"),
        };
        assert!(again.contains("already open"), "got {again}");
    }

    #[test]
    fn a_reorg_rebuilds_the_amm_pools_from_the_adopted_branch() {
        let (records, notes, nullifiers, _) = amm_records();
        let mut held = Node::new();
        let block = match held.handle(Request::Draft {
            notes,
            nullifiers,
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: records,
        }) {
            Response::Drafted { block, .. } => block,
            other => panic!("expected draft, got {other:?}"),
        };
        submit_ok(&mut held, &block);
        assert_eq!(held.amm().list().count(), 1);

        // A longer branch that carries no AMM records: after the reorg the
        // pools are the branch's (none), never the abandoned chain's.
        let mut branch = Node::new();
        for note in [31u8, 32] {
            let block = draft_note(&mut branch, note);
            submit_ok(&mut branch, &block);
        }
        held.reorg(&branch.blocks_from(1, 10)).expect("reorg");
        assert_eq!(held.amm().list().count(), 0);
    }

    #[test]
    fn an_amm_record_must_name_notes_the_block_carries() {
        let mut node = Node::new();
        let open = hex::encode(PoolOp::open(amm_key(), 10 * WAD, 100 * WAD).encode());
        // The record derives a pool note, but the block carries none.
        let error = match node.handle(Request::Draft {
            notes: Vec::new(),
            nullifiers: Vec::new(),
            mints: Vec::new(),
            renounces: Vec::new(),
            amm: vec![open],
        }) {
            Response::Error(error) => error.message,
            other => panic!("expected a rejection, got {other:?}"),
        };
        assert!(error.contains("amm record 0") && error.contains("not in the block"), "got {error}");
        // Nothing moved: the refused draft left no pool behind.
        assert!(matches!(node.handle(Request::Pools), Response::Pools(pools) if pools.is_empty()));
    }
}
