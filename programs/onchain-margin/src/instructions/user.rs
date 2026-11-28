use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

use crate::{
    constants::*,
    error::ErrorCode,
    health::account_health,
    state::{Exchange, MarginAccount},
};

#[derive(Accounts)]
pub struct OpenAccount<'info> {
    #[account(mut)]
    pub owner: Signer<'info>,
    #[account(
        init,
        payer = owner,
        space = 8 + MarginAccount::INIT_SPACE,
        seeds = [MARGIN_SEED, owner.key().as_ref()],
        bump
    )]
    pub margin: Account<'info, MarginAccount>,
    pub system_program: Program<'info, System>,
}

pub fn handle_open_account(ctx: Context<OpenAccount>) -> Result<()> {
    let margin = &mut ctx.accounts.margin;
    margin.owner = ctx.accounts.owner.key();
    margin.bump = ctx.bumps.margin;
    Ok(())
}

/// The vault must be the one that holds the collateral listed at `index`.
fn check_vault(exchange: &Exchange, index: u8, vault: &TokenAccount) -> Result<usize> {
    let index = usize::from(index);
    require!(
        index < usize::from(exchange.collateral_count),
        ErrorCode::BadIndex
    );
    require_keys_eq!(
        vault.mint,
        exchange.collaterals[index].mint,
        ErrorCode::WrongVault
    );
    Ok(index)
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    pub owner: Signer<'info>,
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.bump)]
    pub exchange: Account<'info, Exchange>,
    #[account(mut, seeds = [MARGIN_SEED, owner.key().as_ref()], bump = margin.bump)]
    pub margin: Account<'info, MarginAccount>,
    #[account(mut, seeds = [VAULT_SEED, vault.mint.as_ref()], bump)]
    pub vault: Account<'info, TokenAccount>,
    #[account(mut)]
    pub owner_tokens: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

pub fn handle_deposit(ctx: Context<Deposit>, index: u8, amount: u64) -> Result<()> {
    require!(amount > 0, ErrorCode::BadAmount);
    let index = check_vault(&ctx.accounts.exchange, index, &ctx.accounts.vault)?;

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

    let held = &mut ctx.accounts.margin.collateral[index];
    *held = held.checked_add(amount).ok_or(ErrorCode::Overflow)?;
    Ok(())
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    pub owner: Signer<'info>,
    #[account(seeds = [EXCHANGE_SEED], bump = exchange.bump)]
    pub exchange: Account<'info, Exchange>,
    #[account(mut, seeds = [MARGIN_SEED, owner.key().as_ref()], bump = margin.bump)]
    pub margin: Account<'info, MarginAccount>,
    #[account(mut, seeds = [VAULT_SEED, vault.mint.as_ref()], bump)]
    pub vault: Account<'info, TokenAccount>,
    #[account(mut)]
    pub owner_tokens: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

pub fn handle_withdraw(ctx: Context<Withdraw>, index: u8, amount: u64) -> Result<()> {
    require!(amount > 0, ErrorCode::BadAmount);
    let index = check_vault(&ctx.accounts.exchange, index, &ctx.accounts.vault)?;

    let held = &mut ctx.accounts.margin.collateral[index];
    *held = held
        .checked_sub(amount)
        .ok_or(ErrorCode::InsufficientCollateral)?;

    let health = account_health(
        &ctx.accounts.exchange,
        &ctx.accounts.margin,
        ctx.remaining_accounts,
        Clock::get()?.slot,
    )?;
    require!(health.meets_initial(), ErrorCode::BelowInitialMargin);

    let seeds: &[&[u8]] = &[EXCHANGE_SEED, &[ctx.accounts.exchange.bump]];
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
