//! Research prototypes for drypt's open spikes.
//!
//! Nothing here is production cryptography: the code is unaudited, not
//! constant-time and is not wired into the protocol. It exists to measure the
//! options in `docs/research-spikes.md` so decisions can cite real numbers.
//!
//! - [`field`]: the Goldilocks field, the arithmetic everything else uses.
//! - [`fft`]: radix-2 NTT and low-degree extension.
//! - [`merkle`]: BLAKE3 Merkle commitments.
//! - [`fri`]: a FRI low-degree proof over those commitments.
//! - [`range`]: a range proof plus amount conservation over committed amounts.
//! - [`noninclusion`]: a sorted-set non-inclusion proof for unspentness (I3).

#![forbid(unsafe_code)]

pub mod fft;
pub mod field;
pub mod fri;
pub mod merkle;
pub mod noninclusion;
pub mod range;
