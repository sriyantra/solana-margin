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
const BTC_INDEX: u8 = 1;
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

#[test]
fn a_fill_within_initial_margin_opens_a_position() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(5_000 * USD);

    env.fill(&user, BTC_MARKET, HALF).unwrap();

    assert_eq!(
        env.account(&user).positions[0],
        Position {
            size: HALF,
            entry_notional: 30_000 * USD,
        }
    );
    assert_eq!(env.health(&user), report(5_000, 3_000, 1_500));
}

#[test]
fn a_fill_below_initial_margin_is_refused() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(2_999 * USD);

    assert_eq!(
        custom_error(env.fill(&user, BTC_MARKET, HALF)),
        code(ErrorCode::BelowInitialMargin)
    );
    assert_eq!(
        custom_error(env.fill(&user, BTC_MARKET, -HALF)),
        code(ErrorCode::BelowInitialMargin)
    );
    assert_eq!(env.account(&user).positions[0], Position::default());
    assert_eq!(env.health(&user), report(2_999, 0, 0));
}

#[test]
fn a_withdrawal_below_initial_margin_is_refused() {
    let mut env = Env::listed();
    let (user, dollars) = env.user_with(5_000 * USD);
    let usdc = env.usdc;
    env.fill(&user, BTC_MARKET, HALF).unwrap();

    assert_eq!(
        custom_error(env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 2_000 * USD + 1)),
        code(ErrorCode::BelowInitialMargin)
    );
    env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 2_000 * USD)
        .unwrap();
    assert_eq!(env.health(&user), report(3_000, 3_000, 1_500));
}

#[test]
fn health_follows_the_price() {
    let mut env = Env::listed();
    let (long, _) = env.user_with(5_000 * USD);
    let (short, _) = env.user_with(5_000 * USD);
    env.fill(&long, BTC_MARKET, HALF).unwrap();
    env.fill(&short, BTC_MARKET, -HALF).unwrap();

    env.set_btc(62_000);
    assert_eq!(env.health(&long), report(6_000, 3_100, 1_550));
    assert_eq!(env.health(&short), report(4_000, 3_100, 1_550));

    env.set_btc(50_000);
    assert_eq!(env.health(&long), report(0, 2_500, 1_250));
    assert_eq!(env.health(&short), report(10_000, 2_500, 1_250));

    env.set_btc(48_000);
    assert_eq!(env.health(&long), report(-1_000, 2_400, 1_200));
}

#[test]
fn closing_part_of_a_position_realizes_profit() {
    let mut env = Env::listed();
    let (user, dollars) = env.user_with(5_000 * USD);
    let usdc = env.usdc;
    env.fill(&user, BTC_MARKET, HALF).unwrap();
    env.set_btc(62_000);

    env.fill(&user, BTC_MARKET, -HALF / 2).unwrap();
    let account = env.account(&user);
    assert_eq!(account.cash, 500 * DOLLAR);
    assert_eq!(
        account.positions[0],
        Position {
            size: HALF / 2,
            entry_notional: 15_000 * USD,
        }
    );
    assert_eq!(env.health(&user), report(6_000, 1_550, 775));

    env.fill(&user, BTC_MARKET, -HALF / 2).unwrap();
    let account = env.account(&user);
    assert_eq!(account.cash, 1_000 * DOLLAR);
    assert_eq!(account.positions[0], Position::default());

    // Profit is a claim on the exchange, not tokens in this account's name.
    assert_eq!(
        custom_error(env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 5_000 * USD + 1)),
        code(ErrorCode::InsufficientCollateral)
    );
}

#[test]
fn a_loss_stays_owed_after_the_position_is_closed() {
    let mut env = Env::listed();
    let (user, dollars) = env.user_with(5_000 * USD);
    let usdc = env.usdc;
    env.fill(&user, BTC_MARKET, HALF).unwrap();
    env.set_btc(58_000);
    env.fill(&user, BTC_MARKET, -HALF).unwrap();

    assert_eq!(env.account(&user).cash, -1_000 * DOLLAR);
    assert_eq!(env.health(&user), report(4_000, 0, 0));
    assert_eq!(
        custom_error(env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 4_000 * USD + 1)),
        code(ErrorCode::BelowInitialMargin)
    );
    env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 4_000 * USD)
        .unwrap();
}

#[test]
fn below_initial_margin_a_position_can_shrink_but_not_grow() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(5_000 * USD);
    env.fill(&user, BTC_MARKET, HALF).unwrap();
    env.set_btc(55_000);
    assert_eq!(env.health(&user), report(2_500, 2_750, 1_375));

    assert_eq!(
        custom_error(env.fill(&user, BTC_MARKET, 1)),
        code(ErrorCode::BelowInitialMargin)
    );
    assert_eq!(
        custom_error(env.fill(&user, BTC_MARKET, -3 * HALF)),
        code(ErrorCode::BelowInitialMargin)
    );
    env.fill(&user, BTC_MARKET, -HALF / 2).unwrap();
    assert_eq!(env.account(&user).positions[0].size, HALF / 2);
}

#[test]
fn a_larger_fill_on_the_other_side_flips_the_position() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(10_000 * USD);
    env.fill(&user, BTC_MARKET, HALF).unwrap();
    env.set_btc(62_000);

    env.fill(&user, BTC_MARKET, -2 * HALF).unwrap();
    let account = env.account(&user);
    assert_eq!(account.cash, 1_000 * DOLLAR);
    assert_eq!(
        account.positions[0],
        Position {
            size: -HALF,
            entry_notional: 31_000 * USD,
        }
    );
}

#[test]
fn coin_collateral_counts_after_its_haircut() {
    let mut env = Env::listed();
    let user = env.user();
    let wbtc = env.wbtc;
    let coins = env.tokens(&wbtc, &user.pubkey(), BTC);
    env.deposit(&user, BTC_INDEX, &wbtc, &coins, BTC / 10)
        .unwrap();
    assert_eq!(env.health(&user), report(5_400, 0, 0));

    env.fill(&user, BTC_MARKET, HALF).unwrap();
    env.set_btc(50_000);
    // The coin is worth 5,000 less 10%, and the long has lost 5,000.
    assert_eq!(env.health(&user), report(-500, 2_500, 1_250));
}

#[test]
fn a_fill_that_does_not_fit_is_refused() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(5_000 * USD);

    for size in [i64::MAX, i64::MIN, i64::MIN + 1] {
        assert_eq!(
            custom_error(env.fill(&user, BTC_MARKET, size)),
            code(ErrorCode::Overflow)
        );
    }
    assert_eq!(env.account(&user).positions[0], Position::default());
}

#[test]
fn fill_refusals() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(5_000 * USD);

    assert_eq!(
        custom_error(env.fill(&user, BTC_MARKET, 0)),
        code(ErrorCode::BadSize)
    );
    assert_eq!(
        custom_error(env.fill(&user, 1, HALF)),
        code(ErrorCode::BadIndex)
    );
    assert_eq!(
        custom_error(env.fill_with(&user, BTC_MARKET, HALF, vec![])),
        code(ErrorCode::MissingFeed)
    );

    let priced_at = env.read::<PriceFeed>(&feed(BTC_FEED)).slot;
    env.svm.warp_to_slot(priced_at + MAX_PRICE_AGE + 1);
    assert_eq!(
        custom_error(env.fill(&user, BTC_MARKET, HALF)),
        code(ErrorCode::StalePrice)
    );
}

#[test]
fn health_of_an_account_with_a_stale_price_is_refused() {
    let mut env = Env::listed();
    let (user, _) = env.user_with(5_000 * USD);
    env.fill(&user, BTC_MARKET, HALF).unwrap();

    let priced_at = env.read::<PriceFeed>(&feed(BTC_FEED)).slot;
    env.svm.warp_to_slot(priced_at + MAX_PRICE_AGE + 1);
    assert_eq!(
        custom_error(env.check_health(&user.pubkey())),
        code(ErrorCode::StalePrice)
    );
}
