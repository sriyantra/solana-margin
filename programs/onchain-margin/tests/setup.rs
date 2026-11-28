mod common;

use {
    common::*,
    onchain_margin::{error::ErrorCode, state::*},
    solana_signer::Signer,
};

#[test]
fn initialize_records_the_admin() {
    let env = Env::initialized();
    let exchange: Exchange = env.read(&exchange());
    assert_eq!(exchange.admin, env.admin.pubkey());
    assert_eq!(exchange.max_price_age, MAX_PRICE_AGE);
    assert_eq!(exchange.collateral_count, 0);
    assert_eq!(exchange.market_count, 0);
}

#[test]
fn initialize_runs_once() {
    let mut env = Env::initialized();
    let other = env.funded();
    assert_eq!(custom_error(env.initialize(&other, 1)), ALREADY_IN_USE);
}

#[test]
fn initialize_refuses_a_zero_price_age() {
    let mut env = Env::new();
    let admin = env.admin.insecure_clone();
    assert_eq!(
        custom_error(env.initialize(&admin, 0)),
        code(ErrorCode::BadPriceAge)
    );
}

#[test]
fn only_the_admin_creates_feeds_and_sets_prices() {
    let mut env = Env::initialized();
    let admin = env.admin.insecure_clone();
    let other = env.funded();

    assert_eq!(custom_error(env.create_feed(&other, BTC_FEED)), HAS_ONE);
    env.create_feed(&admin, BTC_FEED).unwrap();
    assert_eq!(
        custom_error(env.set_price(&other, BTC_FEED, 60_000 * USD)),
        HAS_ONE
    );
}

#[test]
fn set_price_stamps_the_slot() {
    let mut env = Env::initialized();
    let admin = env.admin.insecure_clone();
    env.create_feed(&admin, BTC_FEED).unwrap();

    env.svm.warp_to_slot(77);
    env.set_price(&admin, BTC_FEED, 60_000 * USD).unwrap();
    let feed: PriceFeed = env.read(&feed(BTC_FEED));
    assert_eq!(
        (feed.id, feed.price, feed.slot),
        (BTC_FEED, 60_000 * USD, 77)
    );

    assert_eq!(
        custom_error(env.set_price(&admin, BTC_FEED, 0)),
        code(ErrorCode::BadPrice)
    );
}

#[test]
fn add_collateral_lists_the_mint_and_opens_its_vault() {
    let mut env = Env::initialized();
    let admin = env.admin.insecure_clone();
    let usdc = env.mint(6);
    let wbtc = env.mint(8);
    env.create_feed(&admin, USDC_FEED).unwrap();
    env.create_feed(&admin, BTC_FEED).unwrap();

    env.add_collateral(&admin, &usdc, USDC_FEED, 0).unwrap();
    env.add_collateral(&admin, &wbtc, BTC_FEED, 1_000).unwrap();

    let exchange: Exchange = env.read(&exchange());
    assert_eq!(exchange.collateral_count, 2);
    assert_eq!(
        exchange.collaterals[1],
        Collateral {
            mint: wbtc,
            vault: vault(&wbtc),
            feed: feed(BTC_FEED),
            haircut_bps: 1_000,
            decimals: 8,
            _padding: [0; 1],
        }
    );

    let vault: anchor_spl::token::TokenAccount = env.read(&vault(&wbtc));
    assert_eq!(vault.mint, wbtc);
    assert_eq!(vault.owner, common::exchange());
    assert_eq!(vault.amount, 0);
}

#[test]
fn add_collateral_refusals() {
    let mut env = Env::initialized();
    let admin = env.admin.insecure_clone();
    let other = env.funded();
    let usdc = env.mint(6);
    let wbtc = env.mint(8);
    let third = env.mint(9);
    env.create_feed(&admin, USDC_FEED).unwrap();

    assert_eq!(
        custom_error(env.add_collateral(&other, &usdc, USDC_FEED, 0)),
        HAS_ONE
    );
    assert_eq!(
        custom_error(env.add_collateral(&admin, &usdc, USDC_FEED, 10_001)),
        code(ErrorCode::BadRate)
    );
    assert_eq!(
        custom_error(env.add_collateral(&admin, &usdc, BTC_FEED, 0)),
        NOT_INITIALIZED
    );

    env.add_collateral(&admin, &usdc, USDC_FEED, 0).unwrap();
    assert_eq!(
        custom_error(env.add_collateral(&admin, &usdc, USDC_FEED, 0)),
        ALREADY_IN_USE
    );
    env.add_collateral(&admin, &wbtc, USDC_FEED, 0).unwrap();
    assert_eq!(
        custom_error(env.add_collateral(&admin, &third, USDC_FEED, 0)),
        code(ErrorCode::TableFull)
    );
}

#[test]
fn add_market_checks_its_rates() {
    let mut env = Env::initialized();
    let admin = env.admin.insecure_clone();
    let other = env.funded();
    env.create_feed(&admin, BTC_FEED).unwrap();

    assert_eq!(
        custom_error(env.add_market(&other, BTC_FEED, 8, 1_000, 500)),
        HAS_ONE
    );
    for (initial, maintenance) in [(500, 1_000), (1_000, 0), (10_001, 500)] {
        assert_eq!(
            custom_error(env.add_market(&admin, BTC_FEED, 8, initial, maintenance)),
            code(ErrorCode::BadRate)
        );
    }
    assert_eq!(
        custom_error(env.add_market(&admin, BTC_FEED, 19, 1_000, 500)),
        code(ErrorCode::BadDecimals)
    );

    for _ in 0..4 {
        env.add_market(&admin, BTC_FEED, 8, 1_000, 500).unwrap();
    }
    assert_eq!(
        custom_error(env.add_market(&admin, BTC_FEED, 8, 1_000, 500)),
        code(ErrorCode::TableFull)
    );

    let exchange: Exchange = env.read(&exchange());
    assert_eq!(exchange.market_count, 4);
    assert_eq!(
        exchange.markets[0],
        Market {
            feed: feed(BTC_FEED),
            initial_bps: 1_000,
            maintenance_bps: 500,
            decimals: 8,
            _padding: [0; 1],
        }
    );
}

#[test]
fn open_account_is_one_per_owner() {
    let mut env = Env::initialized();
    let owner = env.funded();

    env.open_account(&owner).unwrap();
    let account: MarginAccount = env.read(&margin(&owner.pubkey()));
    assert_eq!(account.owner, owner.pubkey());
    assert_eq!(account.cash, 0);
    assert_eq!(account.collateral, [0, 0]);
    assert_eq!(account.positions, [Position::default(); 4]);

    assert_eq!(custom_error(env.open_account(&owner)), ALREADY_IN_USE);
}
