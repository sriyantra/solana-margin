use anchor_lang::prelude::*;

use crate::{
    constants::*,
    error::ErrorCode,
    health::{account_health, market_price},
    math,
    state::{Exchange, MarginAccount, Position},
};

#[derive(Accounts)]
pub struct Liquidate<'info> {
    pub liquidator: Signer<'info>,
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump)]
    pub exchange: AccountLoader<'info, Exchange>,
    /// The account being liquidated. Any account may be named: the check
    /// that protects it is its own health, not who is asking.
    #[account(
        mut,
        constraint = margin.key() != liquidator_margin.key() @ ErrorCode::SelfLiquidation
    )]
    pub margin: AccountLoader<'info, MarginAccount>,
    #[account(
        mut,
        seeds = [MARGIN_SEED, liquidator.key().as_ref()],
        bump = liquidator_margin.load()?.bump
    )]
    pub liquidator_margin: AccountLoader<'info, MarginAccount>,
}

fn add_cash(account: &mut MarginAccount, amount: i64) -> Result<()> {
    account.cash = account
        .cash
        .checked_add(amount)
        .ok_or(ErrorCode::Overflow)?;
    Ok(())
}

/// Moves every position of an account below maintenance margin to the
/// liquidator at the feed price. The liquidated account pays the liquidator
/// a fee on the notional moved. The liquidator must meet initial margin on
/// what it ends up holding.
pub fn handle_liquidate(ctx: Context<Liquidate>) -> Result<()> {
    let exchange = &*ctx.accounts.exchange.load()?;
    let feeds = ctx.remaining_accounts;
    let slot = Clock::get()?.slot;

    let liquidated = &mut *ctx.accounts.margin.load_mut()?;
    let liquidator = &mut *ctx.accounts.liquidator_margin.load_mut()?;
    let health = account_health(exchange, liquidated, feeds, slot)?;
    require!(health.is_liquidatable(), ErrorCode::NotLiquidatable);

    for index in 0..usize::from(exchange.market_count) {
        let position = liquidated.positions[index];
        if position.size == 0 {
            continue;
        }
        let decimals = exchange.markets[index].decimals;
        let price = market_price(exchange, index, feeds, slot)?;
        // `apply_fill` never leaves a size without a negation.
        let closing = position.size.checked_neg().ok_or(ErrorCode::Overflow)?;

        let closed = math::apply_fill(
            position.size,
            position.entry_notional,
            closing,
            price,
            decimals,
        )?;
        liquidated.positions[index] = Position::default();
        add_cash(liquidated, closed.realized)?;

        let taker = liquidator.positions[index];
        let taken = math::apply_fill(
            taker.size,
            taker.entry_notional,
            position.size,
            price,
            decimals,
        )?;
        liquidator.positions[index] = Position {
            size: taken.size,
            entry_notional: taken.entry_notional,
        };
        add_cash(liquidator, taken.realized)?;

        let notional = math::value(position.size.unsigned_abs(), price, decimals)?;
        let fee = i64::try_from(math::fee(notional, LIQUIDATION_FEE_BPS)?)
            .map_err(|_| ErrorCode::Overflow)?;
        add_cash(liquidated, fee.checked_neg().ok_or(ErrorCode::Overflow)?)?;
        add_cash(liquidator, fee)?;
    }

    let health = account_health(exchange, liquidator, feeds, slot)?;
    require!(health.meets_initial(), ErrorCode::BelowInitialMargin);
    Ok(())
}
