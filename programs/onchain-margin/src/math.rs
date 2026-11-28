//! Margin arithmetic in integers.
//!
//! Dollar values are `u64` micro-dollars. Prices are micro-dollars per whole
//! unit of an asset. Amounts and sizes are in the asset's smallest unit.
//! Rates are basis points. Every step is checked, and rounding always goes
//! against the account: what it owns rounds down, what it owes rounds up.

pub const BPS: u64 = 10_000;
pub const MAX_DECIMALS: u8 = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathError {
    Overflow,
    BadDecimals,
    BadRate,
}

pub type MathResult<T> = Result<T, MathError>;

fn unit(decimals: u8) -> MathResult<u128> {
    if decimals > MAX_DECIMALS {
        return Err(MathError::BadDecimals);
    }
    10u128
        .checked_pow(u32::from(decimals))
        .ok_or(MathError::Overflow)
}

fn narrow(value: u128) -> MathResult<u64> {
    u64::try_from(value).map_err(|_| MathError::Overflow)
}

/// Dollar value of `amount` units at `price`, rounded down.
pub fn value(amount: u64, price: u64, decimals: u8) -> MathResult<u64> {
    let product = u128::from(amount)
        .checked_mul(u128::from(price))
        .ok_or(MathError::Overflow)?;
    narrow(product / unit(decimals)?)
}

/// What collateral counts for after its haircut, rounded down.
pub fn collateral_value(
    amount: u64,
    price: u64,
    decimals: u8,
    haircut_bps: u16,
) -> MathResult<u64> {
    let weight = BPS
        .checked_sub(u64::from(haircut_bps))
        .ok_or(MathError::BadRate)?;
    let weighted = u128::from(value(amount, price, decimals)?)
        .checked_mul(u128::from(weight))
        .ok_or(MathError::Overflow)?;
    narrow(weighted / u128::from(BPS))
}

/// Margin required on `notional` at `rate_bps`, rounded up.
pub fn margin(notional: u64, rate_bps: u16) -> MathResult<u64> {
    if u64::from(rate_bps) > BPS {
        return Err(MathError::BadRate);
    }
    let scaled = u128::from(notional)
        .checked_mul(u128::from(rate_bps))
        .ok_or(MathError::Overflow)?;
    let bps = u128::from(BPS);
    let rounded = scaled.checked_add(bps - 1).ok_or(MathError::Overflow)?;
    narrow(rounded / bps)
}

/// Profit or loss of a position of signed `size` that cost `entry_notional`.
/// A long gains when the notional rises above what it paid, a short when it
/// falls below what it received.
pub fn unrealized_pnl(size: i64, entry_notional: u64, notional: u64) -> MathResult<i64> {
    let now = i128::from(notional);
    let entry = i128::from(entry_notional);
    let pnl = if size >= 0 { now - entry } else { entry - now };
    i64::try_from(pnl).map_err(|_| MathError::Overflow)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Health {
    pub equity: i64,
    pub initial: u64,
    pub maintenance: u64,
}

impl Health {
    pub fn add_collateral(&mut self, value: u64) -> MathResult<()> {
        let value = i64::try_from(value).map_err(|_| MathError::Overflow)?;
        self.equity = self.equity.checked_add(value).ok_or(MathError::Overflow)?;
        Ok(())
    }

    pub fn add_position(
        &mut self,
        size: i64,
        entry_notional: u64,
        price: u64,
        decimals: u8,
        initial_bps: u16,
        maintenance_bps: u16,
    ) -> MathResult<()> {
        let notional = value(size.unsigned_abs(), price, decimals)?;
        let pnl = unrealized_pnl(size, entry_notional, notional)?;
        self.equity = self.equity.checked_add(pnl).ok_or(MathError::Overflow)?;
        self.initial = self
            .initial
            .checked_add(margin(notional, initial_bps)?)
            .ok_or(MathError::Overflow)?;
        self.maintenance = self
            .maintenance
            .checked_add(margin(notional, maintenance_bps)?)
            .ok_or(MathError::Overflow)?;
        Ok(())
    }

    /// An action is allowed only if this holds after it.
    pub fn meets_initial(&self) -> bool {
        i128::from(self.equity) >= i128::from(self.initial)
    }

    pub fn is_liquidatable(&self) -> bool {
        i128::from(self.equity) < i128::from(self.maintenance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USD: u64 = 1_000_000;
    const BTC: u64 = 100_000_000;

    #[test]
    fn value_scales_by_the_asset_decimals() {
        assert_eq!(value(BTC / 2, 60_000 * USD, 8), Ok(30_000 * USD));
        assert_eq!(value(1, 60_000 * USD, 8), Ok(600));
    }

    #[test]
    fn value_rounds_down() {
        assert_eq!(value(1, 99, 2), Ok(0));
        assert_eq!(value(3, 50, 2), Ok(1));
    }

    #[test]
    fn value_that_does_not_fit_is_an_error() {
        assert_eq!(value(u64::MAX, u64::MAX, 0), Err(MathError::Overflow));
        assert_eq!(value(u64::MAX, 2, 0), Err(MathError::Overflow));
        assert_eq!(value(1, 1, 19), Err(MathError::BadDecimals));
    }

    #[test]
    fn haircut_lowers_what_collateral_counts_for() {
        assert_eq!(
            collateral_value(BTC, 60_000 * USD, 8, 1_000),
            Ok(54_000 * USD)
        );
        assert_eq!(collateral_value(BTC, 60_000 * USD, 8, 0), Ok(60_000 * USD));
        assert_eq!(collateral_value(BTC, 60_000 * USD, 8, 10_000), Ok(0));
        assert_eq!(
            collateral_value(BTC, 60_000 * USD, 8, 10_001),
            Err(MathError::BadRate)
        );
    }

    #[test]
    fn margin_rounds_up() {
        assert_eq!(margin(30_000 * USD, 500), Ok(1_500 * USD));
        assert_eq!(margin(1, 1), Ok(1));
        assert_eq!(margin(0, 500), Ok(0));
        assert_eq!(margin(u64::MAX, 10_000), Ok(u64::MAX));
        assert_eq!(margin(1, 10_001), Err(MathError::BadRate));
    }

    #[test]
    fn pnl_follows_the_side() {
        assert_eq!(unrealized_pnl(5, 100, 130), Ok(30));
        assert_eq!(unrealized_pnl(5, 100, 70), Ok(-30));
        assert_eq!(unrealized_pnl(-5, 100, 70), Ok(30));
        assert_eq!(unrealized_pnl(-5, 100, 130), Ok(-30));
        assert_eq!(unrealized_pnl(1, 0, u64::MAX), Err(MathError::Overflow));
    }

    fn long_half_btc(collateral: u64, price: u64) -> Health {
        let mut health = Health::default();
        health.add_collateral(collateral).unwrap();
        health
            .add_position(BTC as i64 / 2, 30_000 * USD, price, 8, 1_000, 500)
            .unwrap();
        health
    }

    #[test]
    fn healthy_account() {
        let health = long_half_btc(5_000 * USD, 60_000 * USD);
        assert_eq!(
            health,
            Health {
                equity: 5_000 * USD as i64,
                initial: 3_000 * USD,
                maintenance: 1_500 * USD,
            }
        );
        assert!(health.meets_initial());
        assert!(!health.is_liquidatable());
    }

    #[test]
    fn below_initial_but_not_liquidatable() {
        let health = long_half_btc(2_000 * USD, 60_000 * USD);
        assert!(!health.meets_initial());
        assert!(!health.is_liquidatable());
    }

    #[test]
    fn liquidatable_exactly_below_maintenance() {
        // Equity 5,000 + 0.5 * (p - 60,000). Maintenance 0.025 * p.
        // They meet at p = 25,000 / 0.475 = 52,631.578947...
        let at = long_half_btc(5_000 * USD, 52_631_578_948);
        assert!(!at.is_liquidatable());
        let below = long_half_btc(5_000 * USD, 52_631_578_946);
        assert!(below.is_liquidatable());
    }

    #[test]
    fn equity_can_go_negative() {
        let health = long_half_btc(1_000 * USD, 50_000 * USD);
        assert_eq!(health.equity, -4_000 * USD as i64);
        assert!(health.is_liquidatable());
    }

    #[test]
    fn totals_that_do_not_fit_are_an_error() {
        let mut health = Health::default();
        health.add_collateral(i64::MAX as u64).unwrap();
        assert_eq!(health.add_collateral(1), Err(MathError::Overflow));
        assert_eq!(
            Health::default().add_collateral(u64::MAX),
            Err(MathError::Overflow)
        );

        let mut health = Health::default();
        health
            .add_position(i64::MAX, 0, 1, 0, 10_000, 10_000)
            .unwrap();
        assert_eq!(
            health.add_position(i64::MAX, 0, 1, 0, 10_000, 10_000),
            Err(MathError::Overflow)
        );
    }
}
