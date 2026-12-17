//! drypt-oracle: signed price quotes and the feeder quorum.
//!
//! A price is an observation, never a fact of the chain: someone looked at a
//! market and said what they saw. This crate makes that claim checkable.
//! [`Quote`] is one feeder's ML-DSA-65-signed statement of a price at a time,
//! and [`Quorum`] turns a pile of them into one [`PriceProof`]: the median of
//! the distinct, fresh, policy-member quotes, refused unless enough of the
//! policy agreed and the prices were close enough to be describing one market.
//!
//! One feeder is one voice, however many quotes it sends. The policy is the
//! same two-thirds quorum rule an asset's issuance uses
//! ([`drypt_asset::Policy`]), so a captured minority can neither move the
//! median nor manufacture a proof.
//!
//! Time is the caller's: `now` is Unix milliseconds from the node's clock. A
//! quote's `at` is when its feeder says it observed the price, and a proof is
//! only accepted inside a freshness window, so an old signature cannot be
//! replayed as a current price.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use drypt_asset::{AssetId, Policy};
use drypt_crypto::{dsa_sign, dsa_verify, dsa_verifying_key, hash_parts};
use thiserror::Error;

/// Domain for the bytes a feeder signs.
pub const DOMAIN_QUOTE: &[u8] = b"drypt/oracle/quote/v0";
/// Domain for a feeder commitment.
pub const DOMAIN_FEEDER: &[u8] = b"drypt/oracle/feeder/v0";

/// A feeder's key commitment: how a policy names it.
pub fn feeder_commitment(verifying_key: &[u8]) -> [u8; 32] {
    hash_parts(DOMAIN_FEEDER, &[verifying_key])
}

/// One signed price observation: `price` of one unit of `asset` in
/// `quote_asset`, at `at` Unix milliseconds, by the holder of `key`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    pub asset: AssetId,
    pub quote_asset: AssetId,
    /// In WAD: quote units per one whole unit of `asset`.
    pub price: u128,
    /// Unix milliseconds, as the feeder observed it.
    pub at: u64,
    /// The ML-DSA-65 verifying key that signed, revealed with the quote.
    pub key: Vec<u8>,
    pub signature: Vec<u8>,
}

impl Quote {
    /// The exact bytes a feeder signs. Fixed-width fields, so unambiguous.
    pub fn message(asset: &AssetId, quote_asset: &AssetId, price: u128, at: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(DOMAIN_QUOTE.len() + 32 + 32 + 16 + 8);
        out.extend_from_slice(DOMAIN_QUOTE);
        out.extend_from_slice(asset);
        out.extend_from_slice(quote_asset);
        out.extend_from_slice(&price.to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out
    }

    /// Signs one observation with a feeder's ML-DSA-65 seed.
    pub fn sign(
        seed: &[u8; 32],
        asset: AssetId,
        quote_asset: AssetId,
        price: u128,
        at: u64,
    ) -> Self {
        Self {
            asset,
            quote_asset,
            price,
            at,
            key: dsa_verifying_key(seed),
            signature: dsa_sign(seed, &Self::message(&asset, &quote_asset, price, at)),
        }
    }

    /// The commitment of the signing key.
    pub fn feeder(&self) -> [u8; 32] {
        feeder_commitment(&self.key)
    }

    /// Whether the signature verifies for this quote's own fields.
    pub fn signed(&self) -> bool {
        dsa_verify(
            &self.key,
            &Self::message(&self.asset, &self.quote_asset, self.price, self.at),
            &self.signature,
        )
    }
}

/// Why a proof could not be built.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum OracleError {
    #[error("the quote's key is not a member of the feeder policy")]
    UnknownFeeder,
    #[error("a feeder quoted twice")]
    DuplicateFeeder,
    #[error("the quote's signature does not verify")]
    BadSignature,
    #[error("the quote is dated in the future")]
    NotYet,
    #[error("the quote is older than the freshness window")]
    Stale,
    #[error("{} quotes, but the policy needs {}", .have, .need)]
    NoQuorum { have: usize, need: usize },
    #[error("the quotes disagree by more than the spread bound")]
    Dispersed,
    #[error("the median price is zero")]
    ZeroPrice,
}

/// The price a quorum agreed on, with the evidence it rests on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceProof {
    pub asset: AssetId,
    pub quote_asset: AssetId,
    /// The median of the accepted quotes (the lower median for an even count).
    pub price: u128,
    /// The oldest accepted quote's time: a proof is no fresher than its
    /// stalest input.
    pub at: u64,
    /// The distinct feeders counted, sorted by commitment.
    pub feeders: Vec<[u8; 32]>,
}

/// The feeder set and the bounds a price must satisfy.
#[derive(Clone, Debug)]
pub struct Quorum {
    policy: Policy,
    max_age_ms: u64,
    max_spread_bps: u16,
}

impl Quorum {
    /// A quorum over `policy`, accepting quotes at most `max_age_ms` old and
    /// spread at most `max_spread_bps` apart around the median.
    pub fn new(policy: Policy, max_age_ms: u64, max_spread_bps: u16) -> Self {
        Self {
            policy,
            max_age_ms,
            max_spread_bps: max_spread_bps.min(10_000),
        }
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn max_age_ms(&self) -> u64 {
        self.max_age_ms
    }

    pub fn max_spread_bps(&self) -> u16 {
        self.max_spread_bps
    }

    /// Combines the quotes for `(asset, quote_asset)` into one price.
    ///
    /// Quotes for another pair are ignored: a caller may hold a whole feed.
    /// Every quote for the requested pair is checked, and any of them being a
    /// non-member, a duplicate, forged, stale or from the future refuses the
    /// whole proof rather than being silently dropped.
    pub fn price(
        &self,
        quotes: &[Quote],
        asset: &AssetId,
        quote_asset: &AssetId,
        now: u64,
    ) -> Result<PriceProof, OracleError> {
        let mut seen = BTreeSet::new();
        let mut accepted = Vec::new();
        for quote in quotes {
            if quote.asset != *asset || quote.quote_asset != *quote_asset {
                continue;
            }
            let feeder = quote.feeder();
            if !self.policy.contains(&feeder) {
                return Err(OracleError::UnknownFeeder);
            }
            if !seen.insert(feeder) {
                return Err(OracleError::DuplicateFeeder);
            }
            if !quote.signed() {
                return Err(OracleError::BadSignature);
            }
            if quote.at > now {
                return Err(OracleError::NotYet);
            }
            if now - quote.at > self.max_age_ms {
                return Err(OracleError::Stale);
            }
            accepted.push((feeder, quote));
        }
        let need = self.policy.threshold();
        if accepted.len() < need {
            return Err(OracleError::NoQuorum {
                have: accepted.len(),
                need,
            });
        }
        accepted.sort_by_key(|(_, quote)| quote.price);
        let prices: Vec<u128> = accepted.iter().map(|(_, quote)| quote.price).collect();
        let price = prices[(prices.len() - 1) / 2];
        if price == 0 {
            return Err(OracleError::ZeroPrice);
        }
        // spread / price <= bps / 10_000, checked as spread <= price * bps / 10_000.
        // The product is checked: a price so large it overflows is refused
        // rather than rounded into acceptance.
        let spread = prices[prices.len() - 1] - prices[0];
        let allowed = price
            .checked_mul(u128::from(self.max_spread_bps))
            .map(|scaled| scaled / 10_000);
        match allowed {
            Some(allowed) if spread <= allowed => {}
            _ => return Err(OracleError::Dispersed),
        }
        let at = accepted.iter().map(|(_, quote)| quote.at).min().unwrap_or(now);
        let mut feeders: Vec<[u8; 32]> = accepted.into_iter().map(|(feeder, _)| feeder).collect();
        feeders.sort_unstable();
        Ok(PriceProof {
            asset: *asset,
            quote_asset: *quote_asset,
            price,
            at,
            feeders,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEDS: [[u8; 32]; 4] = [[1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]];
    const ASSET: AssetId = [0xab; 32];
    const UNIT: AssetId = [0u8; 32];
    const NOW: u64 = 1_766_000_000_000;

    fn policy_of(seeds: &[[u8; 32]]) -> Policy {
        Policy::new(seeds.iter().map(|seed| feeder_commitment(&dsa_verifying_key(seed))))
            .expect("policy")
    }

    fn quorum(seeds: &[[u8; 32]]) -> Quorum {
        Quorum::new(policy_of(seeds), 60_000, 500)
    }

    fn quote(seed: &[u8; 32], price: u128, at: u64) -> Quote {
        Quote::sign(seed, ASSET, UNIT, price, at)
    }

    const WAD: u128 = 1_000_000_000_000_000_000;

    #[test]
    fn a_quorum_yields_the_median_of_distinct_feeders() {
        let quorum = quorum(&SEEDS);
        let quotes = vec![
            quote(&SEEDS[0], 104 * WAD, NOW - 1),
            quote(&SEEDS[1], 106 * WAD, NOW - 2),
            quote(&SEEDS[2], 105 * WAD, NOW - 3),
        ];
        let proof = quorum.price(&quotes, &ASSET, &UNIT, NOW).expect("proof");
        assert_eq!(proof.price, 105 * WAD);
        assert_eq!(proof.at, NOW - 3, "the oldest input dates the proof");
        let mut feeders: Vec<_> = SEEDS[..3].iter().map(|seed| feeder_commitment(&dsa_verifying_key(seed))).collect();
        feeders.sort_unstable();
        assert_eq!(proof.feeders, feeders);
    }

    #[test]
    fn one_feeder_is_one_voice() {
        let quorum = quorum(&SEEDS);
        let quotes = vec![
            quote(&SEEDS[0], 100, NOW),
            quote(&SEEDS[0], 200, NOW),
            quote(&SEEDS[1], 100, NOW),
        ];
        assert_eq!(
            quorum.price(&quotes, &ASSET, &UNIT, NOW),
            Err(OracleError::DuplicateFeeder)
        );
    }

    #[test]
    fn a_non_member_cannot_vote() {
        let quorum = quorum(&SEEDS);
        let quotes = vec![
            quote(&SEEDS[0], 100, NOW),
            quote(&SEEDS[1], 100, NOW),
            quote(&SEEDS[2], 100, NOW),
            quote(&[9u8; 32], 1_000, NOW),
        ];
        assert_eq!(
            quorum.price(&quotes, &ASSET, &UNIT, NOW),
            Err(OracleError::UnknownFeeder)
        );
    }

    #[test]
    fn a_forged_quote_is_refused() {
        let quorum = quorum(&SEEDS);
        let mut forged = quote(&SEEDS[0], 100, NOW);
        forged.price = u128::MAX;
        let quotes = vec![forged, quote(&SEEDS[1], 100, NOW), quote(&SEEDS[2], 100, NOW)];
        assert_eq!(
            quorum.price(&quotes, &ASSET, &UNIT, NOW),
            Err(OracleError::BadSignature)
        );
    }

    #[test]
    fn time_is_bounded_on_both_sides() {
        let quorum = quorum(&SEEDS);
        let quotes = |at| {
            vec![
                quote(&SEEDS[0], 100, at),
                quote(&SEEDS[1], 100, at),
                quote(&SEEDS[2], 100, at),
            ]
        };
        assert_eq!(
            quorum.price(&quotes(NOW + 1), &ASSET, &UNIT, NOW),
            Err(OracleError::NotYet)
        );
        assert_eq!(
            quorum.price(&quotes(NOW - 60_001), &ASSET, &UNIT, NOW),
            Err(OracleError::Stale)
        );
        assert!(quorum.price(&quotes(NOW - 60_000), &ASSET, &UNIT, NOW).is_ok());
    }

    #[test]
    fn too_few_quotes_is_no_quorum() {
        let quorum = quorum(&SEEDS);
        let quotes = vec![quote(&SEEDS[0], 100, NOW), quote(&SEEDS[1], 100, NOW)];
        assert_eq!(
            quorum.price(&quotes, &ASSET, &UNIT, NOW),
            Err(OracleError::NoQuorum { have: 2, need: 3 })
        );
    }

    #[test]
    fn disagreement_beyond_the_spread_bound_is_refused() {
        let quorum = quorum(&SEEDS);
        let wide = vec![
            quote(&SEEDS[0], 100 * WAD, NOW),
            quote(&SEEDS[1], 100 * WAD, NOW),
            quote(&SEEDS[2], 106 * WAD, NOW),
        ];
        // 6% spread against a 5% bound.
        assert_eq!(
            quorum.price(&wide, &ASSET, &UNIT, NOW),
            Err(OracleError::Dispersed)
        );
        let close = vec![
            quote(&SEEDS[0], 100 * WAD, NOW),
            quote(&SEEDS[1], 101 * WAD, NOW),
            quote(&SEEDS[2], 104 * WAD, NOW),
        ];
        assert_eq!(
            quorum.price(&close, &ASSET, &UNIT, NOW).expect("proof").price,
            101 * WAD
        );
    }

    #[test]
    fn another_pair_is_ignored_and_a_zero_price_is_refused() {
        let quorum = quorum(&SEEDS);
        let other = Quote::sign(&[9u8; 32], [0xcd; 32], UNIT, 1, NOW);
        let zero = vec![
            quote(&SEEDS[0], 0, NOW),
            quote(&SEEDS[1], 0, NOW),
            quote(&SEEDS[2], 0, NOW),
        ];
        assert_eq!(
            quorum.price(&zero, &ASSET, &UNIT, NOW),
            Err(OracleError::ZeroPrice)
        );
        let quotes = vec![
            other,
            quote(&SEEDS[0], 100, NOW),
            quote(&SEEDS[1], 100, NOW),
            quote(&SEEDS[2], 100, NOW),
        ];
        assert_eq!(quorum.price(&quotes, &ASSET, &UNIT, NOW).expect("proof").price, 100);
    }
}
