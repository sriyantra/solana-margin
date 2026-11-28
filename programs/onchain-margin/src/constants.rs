pub const EXCHANGE_SEED: &[u8] = b"exchange";
pub const FEED_SEED: &[u8] = b"feed";
pub const VAULT_SEED: &[u8] = b"vault";
pub const MARGIN_SEED: &[u8] = b"margin";

pub const MAX_COLLATERALS: usize = 2;
pub const MAX_MARKETS: usize = 4;

/// What a liquidator earns, in basis points of the notional it takes over.
pub const LIQUIDATION_FEE_BPS: u16 = 100;
