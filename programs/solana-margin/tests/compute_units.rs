mod common;

use {common::*, solana_signer::Signer};

const HALF: i64 = BTC as i64 / 2;

/// Runs every instruction once on an account that holds both collaterals
/// and a position, and prints what each cost.
///
/// `cargo test --test compute_units -- --nocapture`
#[test]
fn compute_units_per_instruction() {
    let mut rows: Vec<(&str, u64)> = Vec::new();
    let mut env = Env::new();
    let admin = env.admin.insecure_clone();
    env.usdc = env.mint(6);
    env.wbtc = env.mint(8);
    let (usdc, wbtc) = (env.usdc, env.wbtc);

    let mut cost = |name, sent: Sent| rows.push((name, sent.unwrap().compute_units_consumed));

    cost("initialize", env.initialize(&admin, MAX_PRICE_AGE));
    cost("create_feed", env.create_feed(&admin, USDC_FEED));
    env.create_feed(&admin, BTC_FEED).unwrap();
    cost(
        "add_collateral",
        env.add_collateral(&admin, &usdc, USDC_FEED, 0),
    );
    env.add_collateral(&admin, &wbtc, BTC_FEED, 1_000).unwrap();
    cost(
        "add_market",
        env.add_market(&admin, BTC_FEED, 8, 1_000, 500),
    );
    cost("set_price", env.set_price(&admin, USDC_FEED, USD));
    env.set_btc(60_000);

    let user = env.funded();
    cost("open_account", env.open_account(&user));
    let dollars = env.tokens(&usdc, &user.pubkey(), 10_000 * USD);
    let coins = env.tokens(&wbtc, &user.pubkey(), BTC);
    cost(
        "deposit",
        env.deposit(&user, 0, &usdc, &dollars, 4_000 * USD),
    );
    env.deposit(&user, 1, &wbtc, &coins, BTC / 50).unwrap();
    cost("fill (open)", env.fill(&user, 0, HALF));
    cost("fill (add)", env.fill(&user, 0, 1));
    cost("fill (reduce)", env.fill(&user, 0, -1));
    cost("check_health", env.check_health(&user.pubkey()));
    cost("withdraw", env.withdraw(&user, 0, &usdc, &dollars, USD));

    let (liquidator, _) = env.user_with(10_000 * USD);
    env.set_btc(52_000);
    cost("liquidate", env.liquidate(&liquidator, &user));

    println!();
    for (name, units) in &rows {
        println!("{name:<16}{units:>8}");
    }
}
