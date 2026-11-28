use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

use crate::{
    constants::*,
    error::ErrorCode,
    health::{account_health, market_price},
    math,
    state::{Exchange, HealthReport, MarginAccount, Position},
};

#[derive(Accounts)]
pub struct OpenAccount<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(
        init,
        payer = owner,
        space = 8 + std::mem::size_of::<MarginAccount>(),
        seeds = [MARGIN_SEED, owner.key().as_ref()],
        bump
    )]
    pub margin: AccountLoader<'info, MarginAccount>,
    pub system_program: Program<'info, System>,
}

pub fn handle_open_account(ctx: Context<OpenAccount>) -> Result<()> {
    let mut margin = ctx.accounts.margin.load_init()?;
    margin.owner = ctx.accounts.owner.key();
    margin.bump = ctx.bumps.margin;
    Ok(())
}

/// The vault must be the one that holds the collateral listed at `index`.
/// Its address was derived and stored when the collateral was listed, so
/// comparing with it replaces deriving the address again on every call.
fn check_vault(exchange: &Exchange, index: u8, vault: &Pubkey) -> Result<usize> {
    let index = usize::from(index);
    require!(
        index < usize::from(exchange.collateral_count),
        ErrorCode::BadIndex
    );
    require_keys_eq!(
        *vault,
        exchange.collaterals[index].vault,
        ErrorCode::WrongVault
    );
    Ok(index)
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    pub owner: Signer<'info>,
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump)]
    pub exchange: AccountLoader<'info, Exchange>,
    #[account(
        mut,
        seeds = [MARGIN_SEED, owner.key().as_ref()],
        bump = margin.load()?.bump
    )]
    pub margin: AccountLoader<'info, MarginAccount>,
    #[account(mut)]
    pub vault: Account<'info, TokenAccount>,
    #[account(mut)]
    pub owner_tokens: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

pub fn handle_deposit(ctx: Context<Deposit>, index: u8, amount: u64) -> Result<()> {
    require!(amount > 0, ErrorCode::BadAmount);
    let index = check_vault(
        &*ctx.accounts.exchange.load()?,
        index,
        &ctx.accounts.vault.key(),
    )?;

    token::transfer(
        CpiContext::new(
            ctx.accounts.token_program.key(),
            Transfer {
                from: ctx.accounts.owner_tokens.to_account_info(),
                to: ctx.accounts.vault.to_account_info(),
                authority: ctx.accounts.owner.to_account_info(),
            },
        ),
        amount,
    )?;

    let mut margin = ctx.accounts.margin.load_mut()?;
    let held = &mut margin.collateral[index];
    *held = held.checked_add(amount).ok_or(ErrorCode::Overflow)?;
    Ok(())
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    pub owner: Signer<'info>,
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump)]
    pub exchange: AccountLoader<'info, Exchange>,
    #[account(
        mut,
        seeds = [MARGIN_SEED, owner.key().as_ref()],
        bump = margin.load()?.bump
    )]
    pub margin: AccountLoader<'info, MarginAccount>,
    #[account(mut)]
    pub vault: Account<'info, TokenAccount>,
    #[account(mut)]
    pub owner_tokens: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

pub fn handle_withdraw(ctx: Context<Withdraw>, index: u8, amount: u64) -> Result<()> {
    require!(amount > 0, ErrorCode::BadAmount);

    // The borrows of both accounts end with this block. The exchange is
    // passed to the token program below, which needs it unborrowed.
    let bump = {
        let exchange = ctx.accounts.exchange.load()?;
        let index = check_vault(&exchange, index, &ctx.accounts.vault.key())?;

        let mut margin = ctx.accounts.margin.load_mut()?;
        let held = &mut margin.collateral[index];
        *held = held
            .checked_sub(amount)
            .ok_or(ErrorCode::InsufficientCollateral)?;

        let health = account_health(
            &exchange,
            &margin,
            ctx.remaining_accounts,
            Clock::get()?.slot,
        )?;
        require!(health.meets_initial(), ErrorCode::BelowInitialMargin);
        exchange.bump
    };

    let seeds: &[&[u8]] = &[EXCHANGE_SEED, &[bump]];
    token::transfer(
        CpiContext::new_with_signer(
            ctx.accounts.token_program.key(),
            Transfer {
                from: ctx.accounts.vault.to_account_info(),
                to: ctx.accounts.owner_tokens.to_account_info(),
                authority: ctx.accounts.exchange.to_account_info(),
            },
            &[seeds],
        ),
        amount,
    )
}

#[derive(Accounts)]
pub struct Fill<'info> {
    pub owner: Signer<'info>,
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump)]
    pub exchange: AccountLoader<'info, Exchange>,
    #[account(
        mut,
        seeds = [MARGIN_SEED, owner.key().as_ref()],
        bump = margin.load()?.bump
    )]
    pub margin: AccountLoader<'info, MarginAccount>,
}

/// Fills the owner for signed `size` in a market, at the market's price.
/// There is no order book in this program, so the price feed stands in for
/// the other side of the trade.
pub fn handle_fill(ctx: Context<Fill>, market: u8, size: i64) -> Result<()> {
    require!(size != 0, ErrorCode::BadSize);
    let exchange = ctx.accounts.exchange.load()?;
    let index = usize::from(market);
    require!(
        index < usize::from(exchange.market_count),
        ErrorCode::BadIndex
    );

    let slot = Clock::get()?.slot;
    let price = market_price(&exchange, index, ctx.remaining_accounts, slot)?;
    let mut margin = ctx.accounts.margin.load_mut()?;
    let before = margin.positions[index];
    let filled = math::apply_fill(
        before.size,
        before.entry_notional,
        size,
        price,
        exchange.markets[index].decimals,
    )?;
    margin.positions[index] = Position {
        size: filled.size,
        entry_notional: filled.entry_notional,
    };
    margin.cash = margin
        .cash
        .checked_add(filled.realized)
        .ok_or(ErrorCode::Overflow)?;

    // A fill that only shrinks a position lowers risk, so it is allowed
    // even when the account is already below initial margin.
    let reduces = filled.size.signum() * before.size.signum() >= 0
        && filled.size.unsigned_abs() < before.size.unsigned_abs();
    if !reduces {
        let health = account_health(&exchange, &margin, ctx.remaining_accounts, slot)?;
        require!(health.meets_initial(), ErrorCode::BelowInitialMargin);
    }
    Ok(())
}

#[derive(Accounts)]
pub struct CheckHealth<'info> {
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump)]
    pub exchange: AccountLoader<'info, Exchange>,
    pub margin: AccountLoader<'info, MarginAccount>,
}

pub fn handle_check_health(ctx: Context<CheckHealth>) -> Result<HealthReport> {
    let health = account_health(
        &*ctx.accounts.exchange.load()?,
        &*ctx.accounts.margin.load()?,
        ctx.remaining_accounts,
        Clock::get()?.slot,
    )?;
    Ok(HealthReport {
        equity: health.equity,
        initial: health.initial,
        maintenance: health.maintenance,
    })
}
