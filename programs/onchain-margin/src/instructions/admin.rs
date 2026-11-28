use anchor_lang::prelude::*;
use anchor_spl::token::{Mint, Token, TokenAccount};

use crate::{
    constants::*,
    error::ErrorCode,
    math::{BPS, MAX_DECIMALS},
    state::{Collateral, Exchange, Market, PriceFeed},
};

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(
        init,
        payer = admin,
        space = 8 + std::mem::size_of::<Exchange>(),
        seeds = [EXCHANGE_SEED],
        bump
    )]
    pub exchange: AccountLoader<'info, Exchange>,
    pub system_program: Program<'info, System>,
}

pub fn handle_initialize(ctx: Context<Initialize>, max_price_age: u64) -> Result<()> {
    require!(max_price_age > 0, ErrorCode::BadPriceAge);
    let mut exchange = ctx.accounts.exchange.load_init()?;
    exchange.admin = ctx.accounts.admin.key();
    exchange.bump = ctx.bumps.exchange;
    exchange.max_price_age = max_price_age;
    Ok(())
}

#[derive(Accounts)]
#[instruction(id: u8)]
pub struct CreateFeed<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump, has_one = admin)]
    pub exchange: AccountLoader<'info, Exchange>,
    #[account(
        init,
        payer = admin,
        space = 8 + PriceFeed::INIT_SPACE,
        seeds = [FEED_SEED, &[id]],
        bump
    )]
    pub feed: Account<'info, PriceFeed>,
    pub system_program: Program<'info, System>,
}

pub fn handle_create_feed(ctx: Context<CreateFeed>, id: u8) -> Result<()> {
    let feed = &mut ctx.accounts.feed;
    feed.id = id;
    feed.bump = ctx.bumps.feed;
    Ok(())
}

#[derive(Accounts)]
pub struct SetPrice<'info> {
    pub admin: Signer<'info>,
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump, has_one = admin)]
    pub exchange: AccountLoader<'info, Exchange>,
    #[account(mut, seeds = [FEED_SEED, &[feed.id]], bump = feed.bump)]
    pub feed: Account<'info, PriceFeed>,
}

pub fn handle_set_price(ctx: Context<SetPrice>, price: u64) -> Result<()> {
    require!(price > 0, ErrorCode::BadPrice);
    let feed = &mut ctx.accounts.feed;
    feed.price = price;
    feed.slot = Clock::get()?.slot;
    Ok(())
}

#[derive(Accounts)]
pub struct AddCollateral<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,
    #[account(mut, seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump, has_one = admin)]
    pub exchange: AccountLoader<'info, Exchange>,
    pub mint: Account<'info, Mint>,
    #[account(seeds = [FEED_SEED, &[feed.id]], bump = feed.bump)]
    pub feed: Account<'info, PriceFeed>,
    #[account(
        init,
        payer = admin,
        seeds = [VAULT_SEED, mint.key().as_ref()],
        bump,
        token::mint = mint,
        token::authority = exchange
    )]
    pub vault: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

pub fn handle_add_collateral(ctx: Context<AddCollateral>, haircut_bps: u16) -> Result<()> {
    require!(u64::from(haircut_bps) <= BPS, ErrorCode::BadRate);
    let decimals = ctx.accounts.mint.decimals;
    require!(decimals <= MAX_DECIMALS, ErrorCode::BadDecimals);

    let mut exchange = ctx.accounts.exchange.load_mut()?;
    let count = usize::from(exchange.collateral_count);
    require!(count < MAX_COLLATERALS, ErrorCode::TableFull);
    exchange.collaterals[count] = Collateral {
        mint: ctx.accounts.mint.key(),
        vault: ctx.accounts.vault.key(),
        feed: ctx.accounts.feed.key(),
        haircut_bps,
        decimals,
        _padding: [0; 1],
    };
    exchange.collateral_count += 1;
    Ok(())
}

#[derive(Accounts)]
pub struct AddMarket<'info> {
    pub admin: Signer<'info>,
    #[account(mut, seeds = [EXCHANGE_SEED], bump = exchange.load()?.bump, has_one = admin)]
    pub exchange: AccountLoader<'info, Exchange>,
    #[account(seeds = [FEED_SEED, &[feed.id]], bump = feed.bump)]
    pub feed: Account<'info, PriceFeed>,
}

pub fn handle_add_market(
    ctx: Context<AddMarket>,
    decimals: u8,
    initial_bps: u16,
    maintenance_bps: u16,
) -> Result<()> {
    require!(decimals <= MAX_DECIMALS, ErrorCode::BadDecimals);
    require!(
        maintenance_bps > 0 && maintenance_bps <= initial_bps && u64::from(initial_bps) <= BPS,
        ErrorCode::BadRate
    );

    let mut exchange = ctx.accounts.exchange.load_mut()?;
    let count = usize::from(exchange.market_count);
    require!(count < MAX_MARKETS, ErrorCode::TableFull);
    exchange.markets[count] = Market {
        feed: ctx.accounts.feed.key(),
        initial_bps,
        maintenance_bps,
        decimals,
        _padding: [0; 1],
    };
    exchange.market_count += 1;
    Ok(())
}
