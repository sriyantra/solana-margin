mod common;

use {
    common::*,
    onchain_margin::{
        error::ErrorCode,
        state::{HealthReport, Position, PriceFeed},
    },
    solana_signer::Signer,
};

const USDC_INDEX: u8 = 0;
const BTC_MARKET: u8 = 0;
const HALF: i64 = BTC as i64 / 2;
const DOLLAR: i64 = USD as i64;

fn report(equity: i64, initial: u64, maintenance: u64) -> HealthReport {
    HealthReport {
        equity: equity * DOLLAR,
        initial: initial * USD,
        maintenance: maintenance * USD,
    }
}

/// A long of half a coin on 5,000 dollars, and a liquidator with 10,000.
fn long_and_liquidator(
    env: &mut Env,
) -> (
    solana_keypair::Keypair,
    solana_keypair::Keypair,
    anchor_lang::prelude::Pubkey,
) {
    let (user, dollars) = env.user_with(5_000 * USD);
    let (liquidator, _) = env.user_with(10_000 * USD);
    env.fill(&user, BTC_MARKET, HALF).unwrap();
    (user, liquidator, dollars)
}

#[test]
fn an_account_above_maintenance_margin_cannot_be_liquidated() {
    let mut env = Env::listed();
    let (user, liquidator, _) = long_and_liquidator(&mut env);

    assert_eq!(
        custom_error(env.liquidate(&liquidator, &user)),
        code(ErrorCode::NotLiquidatable)
    );

    // Below initial margin is not enough.
    env.set_btc(55_000);
    assert_eq!(env.health(&user), report(2_500, 2_750, 1_375));
    assert_eq!(
        custom_error(env.liquidate(&liquidator, &user)),
        code(ErrorCode::NotLiquidatable)
    );
    assert_eq!(env.account(&user).positions[0].size, HALF);
}

#[test]
fn liquidation_starts_exactly_below_maintenance_margin() {
    let mut env = Env::listed();
    let admin = env.admin.insecure_clone();
    let (user, liquidator, _) = long_and_liquidator(&mut env);

    // Equity is 5,000 + 0.5 * (p - 60,000) and maintenance is 0.025 * p.
    // They meet at p = 52,631.578947...
    env.set_price(&admin, BTC_FEED, 52_631_578_948).unwrap();
    let health = env.health(&user);
    assert_eq!(health.equity, health.maintenance as i64);
    assert_eq!(
        custom_error(env.liquidate(&liquidator, &user)),
        code(ErrorCode::NotLiquidatable)
    );

    env.set_price(&admin, BTC_FEED, 52_631_578_946).unwrap();
    let health = env.health(&user);
    assert_eq!(health.equity + 1, health.maintenance as i64);
    env.liquidate(&liquidator, &user).unwrap();
    assert_eq!(env.account(&user).positions[0], Position::default());
}

#[test]
fn liquidation_moves_the_position_and_pays_the_fee() {
    let mut env = Env::listed();
    let (user, liquidator, dollars) = long_and_liquidator(&mut env);
    let usdc = env.usdc;
    env.set_btc(52_000);
    assert_eq!(env.health(&user), report(1_000, 2_600, 1_300));

    env.liquidate(&liquidator, &user).unwrap();

    // The long lost 4,000 and paid 1% of 26,000.
    let account = env.account(&user);
    assert_eq!(account.positions[0], Position::default());
    assert_eq!(account.cash, -4_260 * DOLLAR);
    assert_eq!(account.collateral, [5_000 * USD, 0]);
    assert_eq!(env.health(&user), report(740, 0, 0));

    let taker = env.account(&liquidator);
    assert_eq!(
        taker.positions[0],
        Position {
            size: HALF,
            entry_notional: 26_000 * USD,
        }
    );
    assert_eq!(taker.cash, 260 * DOLLAR);
    assert_eq!(env.health(&liquidator), report(10_260, 2_600, 1_300));

    // What is left is the owner's to withdraw.
    assert_eq!(
        custom_error(env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 740 * USD + 1)),
        code(ErrorCode::BelowInitialMargin)
    );
    env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 740 * USD)
        .unwrap();
}

#[test]
fn a_short_is_liquidated_when_the_price_rises() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(5_000 * USD);
    let (liquidator, _) = env.user_with(10_000 * USD);
    env.fill(&user, BTC_MARKET, -HALF).unwrap();

    env.set_btc(66_000);
    assert_eq!(env.health(&user), report(2_000, 3_300, 1_650));
    assert_eq!(
        custom_error(env.liquidate(&liquidator, &user)),
        code(ErrorCode::NotLiquidatable)
    );

    env.set_btc(68_000);
    assert_eq!(env.health(&user), report(1_000, 3_400, 1_700));
    env.liquidate(&liquidator, &user).unwrap();

    assert_eq!(env.account(&user).cash, -4_340 * DOLLAR);
    assert_eq!(
        env.account(&liquidator).positions[0],
        Position {
            size: -HALF,
            entry_notional: 34_000 * USD,
        }
    );
}

#[test]
fn a_liquidator_closing_its_own_opposite_position_realizes_it() {
    let mut env = Env::listed();
    let (user, liquidator, _) = long_and_liquidator(&mut env);
    env.fill(&liquidator, BTC_MARKET, -HALF).unwrap();
    env.set_btc(52_000);

    env.liquidate(&liquidator, &user).unwrap();

    // The liquidator's short from 60,000 is closed at 52,000.
    let taker = env.account(&liquidator);
    assert_eq!(taker.positions[0], Position::default());
    assert_eq!(taker.cash, 4_260 * DOLLAR);
}

#[test]
fn a_liquidator_needs_initial_margin_for_what_it_takes() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(5_000 * USD);
    let (liquidator, _) = env.user_with(2_339 * USD);
    env.fill(&user, BTC_MARKET, HALF).unwrap();
    env.set_btc(52_000);

    // It would hold 2,339 + 260 against 2,600 of initial margin.
    assert_eq!(
        custom_error(env.liquidate(&liquidator, &user)),
        code(ErrorCode::BelowInitialMargin)
    );
    assert_eq!(env.account(&user).positions[0].size, HALF);
    assert_eq!(env.account(&liquidator).cash, 0);
}

#[test]
fn a_loss_larger_than_the_collateral_is_left_as_a_debt() {
    let mut env = Env::listed();
    let (user, liquidator, dollars) = long_and_liquidator(&mut env);
    let usdc = env.usdc;
    env.set_btc(45_000);

    env.liquidate(&liquidator, &user).unwrap();

    assert_eq!(env.account(&user).cash, -7_725 * DOLLAR);
    assert_eq!(env.health(&user), report(-2_725, 0, 0));
    assert_eq!(
        custom_error(env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 1)),
        code(ErrorCode::BelowInitialMargin)
    );
}

#[test]
fn liquidation_refusals() {
    let mut env = Env::listed();
    let (user, liquidator, _) = long_and_liquidator(&mut env);
    let stranger = env.funded();
    env.set_btc(52_000);

    // An account cannot liquidate itself: Anchor refuses one account
    // passed as two writable ones.
    let own = margin(&user.pubkey());
    assert_eq!(
        custom_error(env.liquidate_as(&user, &own, &user.pubkey())),
        DUPLICATE_MUTABLE
    );
    // The receiving account must be the signer's own.
    let other = margin(&liquidator.pubkey());
    assert_eq!(
        custom_error(env.liquidate_as(&stranger, &other, &user.pubkey())),
        SEEDS
    );

    let priced_at = env.read::<PriceFeed>(&feed(BTC_FEED)).slot;
    env.svm.warp_to_slot(priced_at + MAX_PRICE_AGE + 1);
    assert_eq!(
        custom_error(env.liquidate(&liquidator, &user)),
        code(ErrorCode::StalePrice)
    );
}
