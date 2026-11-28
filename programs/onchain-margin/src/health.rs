use anchor_lang::prelude::*;

use crate::{
    error::ErrorCode,
    math::{self, Health},
    state::{Exchange, MarginAccount, PriceFeed},
};

/// Reads one price. The feed must be the account the exchange lists, owned
/// by this program, above zero and no older than the exchange allows.
pub fn price(feed: &AccountInfo, listed: &Pubkey, exchange: &Exchange, slot: u64) -> Result<u64> {
    require_keys_eq!(feed.key(), *listed, ErrorCode::WrongFeed);
    require_keys_eq!(*feed.owner, crate::ID, ErrorCode::WrongFeed);
    let feed = PriceFeed::try_deserialize(&mut &feed.try_borrow_data()?[..])?;
    require!(feed.price > 0, ErrorCode::BadPrice);
    let age = slot.checked_sub(feed.slot).ok_or(ErrorCode::StalePrice)?;
    require!(age <= exchange.max_price_age, ErrorCode::StalePrice);
    Ok(feed.price)
}

/// The price of the market at `index`, from its place in `feeds`.
pub fn market_price(
    exchange: &Exchange,
    index: usize,
    feeds: &[AccountInfo],
    slot: u64,
) -> Result<u64> {
    let position = usize::from(exchange.collateral_count) + index;
    let feed = feeds.get(position).ok_or(ErrorCode::MissingFeed)?;
    price(feed, &exchange.markets[index].feed, exchange, slot)
}

/// Equity and margin requirements of `account` at current prices.
///
/// `feeds` holds the feed of every listed collateral, then of every listed
/// market, in the exchange's order. A feed is only read when the account
/// holds that collateral or has a position in that market.
pub fn account_health(
    exchange: &Exchange,
    account: &MarginAccount,
    feeds: &[AccountInfo],
    slot: u64,
) -> Result<Health> {
    let collaterals = usize::from(exchange.collateral_count);
    let markets = usize::from(exchange.market_count);
    require!(feeds.len() >= collaterals + markets, ErrorCode::MissingFeed);

    let mut health = Health {
        equity: account.cash,
        ..Health::default()
    };
    for (i, collateral) in exchange.collaterals[..collaterals].iter().enumerate() {
        let amount = account.collateral[i];
        if amount == 0 {
            continue;
        }
        let price = price(&feeds[i], &collateral.feed, exchange, slot)?;
        health.add_collateral(math::collateral_value(
            amount,
            price,
            collateral.decimals,
            collateral.haircut_bps,
        )?)?;
    }
    for (i, market) in exchange.markets[..markets].iter().enumerate() {
        let position = account.positions[i];
        if position.size == 0 {
            continue;
        }
        let price = price(&feeds[collaterals + i], &market.feed, exchange, slot)?;
        health.add_position(
            position.size,
            position.entry_notional,
            price,
            market.decimals,
            market.initial_bps,
            market.maintenance_bps,
        )?;
    }
    Ok(health)
}
