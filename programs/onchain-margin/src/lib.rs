pub mod constants;
pub mod error;
pub mod health;
pub mod instructions;
pub mod math;
pub mod state;

use anchor_lang::prelude::*;

pub use constants::*;
pub use instructions::*;
pub use state::*;

declare_id!("6wi53BkYoZCcUi4YdyW8oQR4yRidu2D9LUobwFMNN4Xa");

#[program]
pub mod onchain_margin {
    use super::*;

    pub fn initialize(ctx: Context<Initialize>, max_price_age: u64) -> Result<()> {
        instructions::admin::handle_initialize(ctx, max_price_age)
    }

    pub fn create_feed(ctx: Context<CreateFeed>, id: u8) -> Result<()> {
        instructions::admin::handle_create_feed(ctx, id)
    }

    pub fn set_price(ctx: Context<SetPrice>, price: u64) -> Result<()> {
        instructions::admin::handle_set_price(ctx, price)
    }

    pub fn add_collateral(ctx: Context<AddCollateral>, haircut_bps: u16) -> Result<()> {
        instructions::admin::handle_add_collateral(ctx, haircut_bps)
    }

    pub fn add_market(
        ctx: Context<AddMarket>,
        decimals: u8,
        initial_bps: u16,
        maintenance_bps: u16,
    ) -> Result<()> {
        instructions::admin::handle_add_market(ctx, decimals, initial_bps, maintenance_bps)
    }

    pub fn open_account(ctx: Context<OpenAccount>) -> Result<()> {
        instructions::user::handle_open_account(ctx)
    }

    pub fn deposit(ctx: Context<Deposit>, index: u8, amount: u64) -> Result<()> {
        instructions::user::handle_deposit(ctx, index, amount)
    }

    pub fn withdraw(ctx: Context<Withdraw>, index: u8, amount: u64) -> Result<()> {
        instructions::user::handle_withdraw(ctx, index, amount)
    }

    pub fn fill(ctx: Context<Fill>, market: u8, size: i64) -> Result<()> {
        instructions::user::handle_fill(ctx, market, size)
    }

    pub fn check_health(ctx: Context<CheckHealth>) -> Result<HealthReport> {
        instructions::user::handle_check_health(ctx)
    }

    pub fn liquidate(ctx: Context<Liquidate>) -> Result<()> {
        instructions::liquidate::handle_liquidate(ctx)
    }
}
