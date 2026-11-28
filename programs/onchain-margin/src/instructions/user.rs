use anchor_lang::prelude::*;

use crate::{constants::*, state::MarginAccount};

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
