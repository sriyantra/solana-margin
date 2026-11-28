use anchor_lang::prelude::*;

use crate::constants::{MAX_COLLATERALS, MAX_MARKETS};

/// The one account that holds the exchange's rules: who may change them,
/// which assets count as collateral and which markets can be traded.
#[account]
#[derive(InitSpace)]
pub struct Exchange {
    pub admin: Pubkey,
    pub bump: u8,
    /// A price older than this many slots is refused.
    pub max_price_age: u64,
    pub collateral_count: u8,
    pub market_count: u8,
    pub collaterals: [Collateral; MAX_COLLATERALS],
    pub markets: [Market; MAX_MARKETS],
}

#[derive(
    AnchorSerialize, AnchorDeserialize, InitSpace, Clone, Copy, Default, PartialEq, Eq, Debug,
)]
pub struct Collateral {
    pub mint: Pubkey,
    /// The token account that holds every deposit of this mint.
    pub vault: Pubkey,
    pub feed: Pubkey,
    pub decimals: u8,
    pub haircut_bps: u16,
}

#[derive(
    AnchorSerialize, AnchorDeserialize, InitSpace, Clone, Copy, Default, PartialEq, Eq, Debug,
)]
pub struct Market {
    pub feed: Pubkey,
    pub decimals: u8,
    pub initial_bps: u16,
    pub maintenance_bps: u16,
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
#[account]
#[derive(InitSpace)]
pub struct MarginAccount {
    pub owner: Pubkey,
    pub bump: u8,
    /// Realized profit and loss, in micro-dollars.
    pub cash: i64,
    pub collateral: [u64; MAX_COLLATERALS],
    pub positions: [Position; MAX_MARKETS],
}

#[derive(
    AnchorSerialize, AnchorDeserialize, InitSpace, Clone, Copy, Default, PartialEq, Eq, Debug,
)]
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
