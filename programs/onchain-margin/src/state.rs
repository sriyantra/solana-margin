use anchor_lang::prelude::*;

use crate::constants::{MAX_COLLATERALS, MAX_MARKETS};

// `Exchange` and `MarginAccount` are read in place from the account's bytes
// instead of being decoded into a copy. That needs a fixed layout with no
// gaps, so fields are ordered widest first and padded by hand.

/// The one account that holds the exchange's rules: who may change them,
/// which assets count as collateral and which markets can be traded.
#[account(zero_copy)]
pub struct Exchange {
    pub admin: Pubkey,
    /// A price older than this many slots is refused.
    pub max_price_age: u64,
    pub collaterals: [Collateral; MAX_COLLATERALS],
    pub markets: [Market; MAX_MARKETS],
    pub collateral_count: u8,
    pub market_count: u8,
    pub bump: u8,
    pub _padding: [u8; 5],
}

#[zero_copy]
#[derive(Default, PartialEq, Eq, Debug)]
pub struct Collateral {
    pub mint: Pubkey,
    /// The token account that holds every deposit of this mint.
    pub vault: Pubkey,
    pub feed: Pubkey,
    pub haircut_bps: u16,
    pub decimals: u8,
    pub _padding: [u8; 1],
}

#[zero_copy]
#[derive(Default, PartialEq, Eq, Debug)]
pub struct Market {
    pub feed: Pubkey,
    pub initial_bps: u16,
    pub maintenance_bps: u16,
    pub decimals: u8,
    pub _padding: [u8; 1],
}

/// A price the admin publishes, in micro-dollars per whole unit.
#[account]
#[derive(InitSpace)]
pub struct PriceFeed {
    pub id: u8,
    pub bump: u8,
    pub price: u64,
    pub slot: u64,
}

/// One user's collateral and positions. `collateral[i]` is an amount of
/// `Exchange::collaterals[i]`, and `positions[i]` is in `Exchange::markets[i]`.
#[account(zero_copy)]
pub struct MarginAccount {
    pub owner: Pubkey,
    /// Realized profit and loss, in micro-dollars.
    pub cash: i64,
    pub collateral: [u64; MAX_COLLATERALS],
    pub positions: [Position; MAX_MARKETS],
    pub bump: u8,
    pub _padding: [u8; 7],
}

#[zero_copy]
#[derive(Default, PartialEq, Eq, Debug)]
pub struct Position {
    /// Signed size in the market's smallest unit. Positive is long.
    pub size: i64,
    /// What the position cost, in micro-dollars.
    pub entry_notional: u64,
}

/// What `check_health` returns, in micro-dollars.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct HealthReport {
    pub equity: i64,
    pub initial: u64,
    pub maintenance: u64,
}
