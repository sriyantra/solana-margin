mod common;

use {
    anchor_lang::{solana_program::instruction::Instruction, InstructionData, ToAccountMetas},
    common::*,
    onchain_margin::{error::ErrorCode, state::PriceFeed},
    solana_signer::Signer,
};

const USDC_INDEX: u8 = 0;
const BTC_INDEX: u8 = 1;

#[test]
fn deposit_moves_tokens_into_the_vault() {
    let mut env = Env::listed();
    let user = env.user();
    let (usdc, wbtc) = (env.usdc, env.wbtc);
    let dollars = env.tokens(&usdc, &user.pubkey(), 5_000 * USD);
    let coins = env.tokens(&wbtc, &user.pubkey(), BTC);

    env.deposit(&user, USDC_INDEX, &usdc, &dollars, 2_000 * USD)
        .unwrap();
    env.deposit(&user, BTC_INDEX, &wbtc, &coins, BTC / 4)
        .unwrap();
    env.deposit(&user, BTC_INDEX, &wbtc, &coins, BTC / 4)
        .unwrap();

    assert_eq!(env.account(&user).collateral, [2_000 * USD, BTC / 2]);
    assert_eq!(env.balance(&dollars), 3_000 * USD);
    assert_eq!(env.balance(&vault(&usdc)), 2_000 * USD);
    assert_eq!(env.balance(&coins), BTC / 2);
    assert_eq!(env.balance(&vault(&wbtc)), BTC / 2);
}

#[test]
fn deposit_refusals() {
    let mut env = Env::listed();
    let user = env.user();
    let usdc = env.usdc;
    let dollars = env.tokens(&usdc, &user.pubkey(), 5_000 * USD);

    assert_eq!(
        custom_error(env.deposit(&user, USDC_INDEX, &usdc, &dollars, 0)),
        code(ErrorCode::BadAmount)
    );
    assert_eq!(
        custom_error(env.deposit(&user, 2, &usdc, &dollars, USD)),
        code(ErrorCode::BadIndex)
    );
    assert_eq!(
        custom_error(env.deposit(&user, BTC_INDEX, &usdc, &dollars, USD)),
        code(ErrorCode::WrongVault)
    );
    assert_eq!(
        custom_error(env.deposit(&user, USDC_INDEX, &usdc, &dollars, 5_001 * USD)),
        INSUFFICIENT_FUNDS
    );

    // A token account of the right mint that is not the listed vault.
    let own = env.tokens(&usdc, &user.pubkey(), 0);
    let instruction = Instruction::new_with_bytes(
        onchain_margin::id(),
        &onchain_margin::instruction::Deposit {
            index: USDC_INDEX,
            amount: USD,
        }
        .data(),
        onchain_margin::accounts::Deposit {
            owner: user.pubkey(),
            exchange: exchange(),
            margin: margin(&user.pubkey()),
            vault: own,
            owner_tokens: dollars,
            token_program: anchor_spl::token::spl_token::ID,
        }
        .to_account_metas(None),
    );
    assert_eq!(
        custom_error(env.send(instruction, &user)),
        code(ErrorCode::WrongVault)
    );
    assert_eq!(env.account(&user).collateral, [0, 0]);
}

#[test]
fn deposit_needs_an_open_account() {
    let mut env = Env::listed();
    let stranger = env.funded();
    let usdc = env.usdc;
    let dollars = env.tokens(&usdc, &stranger.pubkey(), USD);
    assert_eq!(
        custom_error(env.deposit(&stranger, USDC_INDEX, &usdc, &dollars, USD)),
        NOT_INITIALIZED
    );
}

#[test]
fn withdraw_returns_tokens() {
    let mut env = Env::listed();
    let user = env.user();
    let usdc = env.usdc;
    let dollars = env.tokens(&usdc, &user.pubkey(), 5_000 * USD);
    env.deposit(&user, USDC_INDEX, &usdc, &dollars, 5_000 * USD)
        .unwrap();

    env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 1_500 * USD)
        .unwrap();

    assert_eq!(env.account(&user).collateral, [3_500 * USD, 0]);
    assert_eq!(env.balance(&dollars), 1_500 * USD);
    assert_eq!(env.balance(&vault(&usdc)), 3_500 * USD);
}

#[test]
fn withdraw_is_limited_to_what_the_account_holds() {
    let mut env = Env::listed();
    let rich = env.user();
    let poor = env.user();
    let usdc = env.usdc;
    let rich_dollars = env.tokens(&usdc, &rich.pubkey(), 5_000 * USD);
    let poor_dollars = env.tokens(&usdc, &poor.pubkey(), 100 * USD);
    env.deposit(&rich, USDC_INDEX, &usdc, &rich_dollars, 5_000 * USD)
        .unwrap();
    env.deposit(&poor, USDC_INDEX, &usdc, &poor_dollars, 100 * USD)
        .unwrap();

    assert_eq!(
        custom_error(env.withdraw(&poor, USDC_INDEX, &usdc, &poor_dollars, 101 * USD)),
        code(ErrorCode::InsufficientCollateral)
    );
    assert_eq!(env.balance(&vault(&usdc)), 5_100 * USD);
}

#[test]
fn withdraw_needs_the_listed_feeds_in_order() {
    let mut env = Env::listed();
    let user = env.user();
    let usdc = env.usdc;
    let dollars = env.tokens(&usdc, &user.pubkey(), 5_000 * USD);
    env.deposit(&user, USDC_INDEX, &usdc, &dollars, 5_000 * USD)
        .unwrap();

    assert_eq!(
        custom_error(env.withdraw_with(&user, USDC_INDEX, &usdc, &dollars, USD, vec![])),
        code(ErrorCode::MissingFeed)
    );
    let mut swapped = feeds();
    swapped.swap(0, 1);
    assert_eq!(
        custom_error(env.withdraw_with(&user, USDC_INDEX, &usdc, &dollars, USD, swapped)),
        code(ErrorCode::WrongFeed)
    );
}

#[test]
fn withdraw_refuses_a_stale_price_for_what_stays_behind() {
    let mut env = Env::listed();
    let admin = env.admin.insecure_clone();
    let user = env.user();
    let usdc = env.usdc;
    let dollars = env.tokens(&usdc, &user.pubkey(), 5_000 * USD);
    env.deposit(&user, USDC_INDEX, &usdc, &dollars, 5_000 * USD)
        .unwrap();

    let priced_at = env.read::<PriceFeed>(&feed(USDC_FEED)).slot;
    env.svm.warp_to_slot(priced_at + MAX_PRICE_AGE);
    env.withdraw(&user, USDC_INDEX, &usdc, &dollars, USD)
        .unwrap();

    env.svm.warp_to_slot(priced_at + MAX_PRICE_AGE + 1);
    assert_eq!(
        custom_error(env.withdraw(&user, USDC_INDEX, &usdc, &dollars, USD)),
        code(ErrorCode::StalePrice)
    );

    env.set_price(&admin, USDC_FEED, USD).unwrap();
    env.withdraw(&user, USDC_INDEX, &usdc, &dollars, USD)
        .unwrap();

    env.svm.warp_to_slot(priced_at + 10_000);
    env.withdraw(&user, USDC_INDEX, &usdc, &dollars, 4_998 * USD)
        .unwrap();
    assert_eq!(env.account(&user).collateral, [0, 0]);
}
