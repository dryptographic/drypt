//! A pool's life: open it, quote a swap, execute it, watch the fee grow the
//! reserves, then burn every share.
//!
//!     cargo run -p drypt-amm --example pool_lifecycle

use drypt_amm::{Amm, Side};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The first deposit sets the price at the geometric mean of the two
    // amounts, so the pool starts with shares = isqrt(a * b).
    let mut pool = Amm::new();
    let opened = pool.add_liquidity(1_000_000, 2_000_000)?;
    println!(
        "open      {} shares for {} A / {} B",
        opened.shares_minted, opened.amount_a, opened.amount_b
    );

    // A quote is read-only: it prices the trade without moving reserves.
    let quote = pool.quote(Side::A, 10_000)?;
    println!(
        "quote     {} A in -> {} B out (fee {}, impact {} WAD)",
        quote.amount_in, quote.amount_out, quote.fee, quote.price_impact
    );

    // Take the quote's own floor so the trade cannot be sandwiched below it.
    let swap = pool.swap(Side::A, 10_000, quote.amount_out)?;
    assert_eq!(swap.amount_out, quote.amount_out);

    // The invariant only grows: the fee stays in the reserves.
    let reserves = pool.pool();
    assert!(reserves.reserve_a * reserves.reserve_b >= 1_000_000u128 * 2_000_000u128);

    // A minimum above the quote is refused, and a refused swap moves nothing.
    assert!(pool.swap(Side::A, 1_000, u128::MAX).is_err());
    assert_eq!(pool.pool(), reserves);

    // Burning every share returns both reserves.
    let out = pool.remove_liquidity(reserves.shares)?;
    println!("close     {} A / {} B back", out.amount_a, out.amount_b);
    assert_eq!(pool.pool().reserve_a, 0);
    assert_eq!(pool.pool().reserve_b, 0);
    Ok(())
}
