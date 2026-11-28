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

/// Dollar value of `amount` units at `price`, rounded up.
pub fn value_up(amount: u64, price: u64, decimals: u8) -> MathResult<u64> {
    let product = u128::from(amount)
        .checked_mul(u128::from(price))
        .ok_or(MathError::Overflow)?;
    let unit = unit(decimals)?;
    let rounded = product.checked_add(unit - 1).ok_or(MathError::Overflow)?;
    narrow(rounded / unit)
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

/// A fee of `rate_bps` on `notional`, rounded down.
pub fn fee(notional: u64, rate_bps: u16) -> MathResult<u64> {
    if u64::from(rate_bps) > BPS {
        return Err(MathError::BadRate);
    }
    let scaled = u128::from(notional)
        .checked_mul(u128::from(rate_bps))
        .ok_or(MathError::Overflow)?;
    narrow(scaled / u128::from(BPS))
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

/// A position after a fill, and the profit or loss the fill realized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filled {
    pub size: i64,
    pub entry_notional: u64,
    pub realized: i64,
}

/// What `amount` units cost a buyer (rounded up) or pay a seller (rounded
/// down).
fn fill_notional(buy: bool, amount: u64, price: u64, decimals: u8) -> MathResult<u64> {
    if buy {
        value_up(amount, price, decimals)
    } else {
        value(amount, price, decimals)
    }
}

/// Applies a fill of signed `delta` at `price` to a position.
///
/// A fill on the position's own side adds to it. A fill on the other side
/// closes that much of it, realizes the difference from its share of the
/// entry notional, and opens the remainder as a new position.
pub fn apply_fill(
    size: i64,
    entry_notional: u64,
    delta: i64,
    price: u64,
    decimals: u8,
) -> MathResult<Filled> {
    let buy = delta > 0;
    let new_size = size.checked_add(delta).ok_or(MathError::Overflow)?;
    // A size must have a negation, or closing it could not be expressed.
    if delta == i64::MIN || new_size == i64::MIN {
        return Err(MathError::Overflow);
    }
    if size == 0 || (size > 0) == buy {
        let added = fill_notional(buy, delta.unsigned_abs(), price, decimals)?;
        return Ok(Filled {
            size: new_size,
            entry_notional: entry_notional
                .checked_add(added)
                .ok_or(MathError::Overflow)?,
            realized: 0,
        });
    }

    let held = size.unsigned_abs();
    let closed = delta.unsigned_abs().min(held);
    let share = u128::from(entry_notional)
        .checked_mul(u128::from(closed))
        .ok_or(MathError::Overflow)?;
    let held_wide = u128::from(held);
    // The closed part's share of the entry: a long's cost rounds up and a
    // short's proceeds round down, so the realized amount rounds against
    // the account. Closing everything releases the entry exactly.
    let released = if size > 0 {
        narrow(
            share
                .checked_add(held_wide - 1)
                .ok_or(MathError::Overflow)?
                / held_wide,
        )?
    } else {
        narrow(share / held_wide)?
    };
    let closing = fill_notional(buy, closed, price, decimals)?;
    let realized = unrealized_pnl(size, released, closing)?;

    let opened = delta.unsigned_abs() - closed;
    let entry_notional = if opened > 0 {
        fill_notional(buy, opened, price, decimals)?
    } else {
        entry_notional - released
    };
    Ok(Filled {
        size: new_size,
        entry_notional,
        realized,
    })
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
    fn fee_rounds_down() {
        assert_eq!(fee(26_000 * USD, 100), Ok(260 * USD));
        assert_eq!(fee(99, 100), Ok(0));
        assert_eq!(fee(u64::MAX, 10_000), Ok(u64::MAX));
        assert_eq!(fee(1, 10_001), Err(MathError::BadRate));
    }

    #[test]
    fn pnl_follows_the_side() {
        assert_eq!(unrealized_pnl(5, 100, 130), Ok(30));
        assert_eq!(unrealized_pnl(5, 100, 70), Ok(-30));
        assert_eq!(unrealized_pnl(-5, 100, 70), Ok(30));
        assert_eq!(unrealized_pnl(-5, 100, 130), Ok(-30));
        assert_eq!(unrealized_pnl(1, 0, u64::MAX), Err(MathError::Overflow));
    }

    #[test]
    fn value_up_rounds_up() {
        assert_eq!(value_up(1, 99, 2), Ok(1));
        assert_eq!(value_up(2, 50, 2), Ok(1));
        assert_eq!(value_up(0, 50, 2), Ok(0));
        assert_eq!(value_up(u64::MAX, 2, 0), Err(MathError::Overflow));
    }

    const P60: u64 = 60_000 * USD;
    const P62: u64 = 62_000 * USD;
    const HALF: i64 = BTC as i64 / 2;

    fn filled(size: i64, entry_notional: u64, realized: i64) -> MathResult<Filled> {
        Ok(Filled {
            size,
            entry_notional,
            realized,
        })
    }

    #[test]
    fn a_fill_opens_and_adds() {
        assert_eq!(
            apply_fill(0, 0, HALF, P60, 8),
            filled(HALF, 30_000 * USD, 0)
        );
        assert_eq!(
            apply_fill(HALF, 30_000 * USD, HALF, P62, 8),
            filled(2 * HALF, 61_000 * USD, 0)
        );
        assert_eq!(
            apply_fill(-HALF, 30_000 * USD, -HALF, P62, 8),
            filled(-2 * HALF, 61_000 * USD, 0)
        );
    }

    #[test]
    fn a_fill_on_the_other_side_realizes_profit_and_loss() {
        assert_eq!(
            apply_fill(HALF, 30_000 * USD, -HALF / 2, P62, 8),
            filled(HALF / 2, 15_000 * USD, 500 * USD as i64)
        );
        assert_eq!(
            apply_fill(HALF, 30_000 * USD, -HALF, P62, 8),
            filled(0, 0, 1_000 * USD as i64)
        );
        assert_eq!(
            apply_fill(-HALF, 30_000 * USD, HALF, P62, 8),
            filled(0, 0, -1_000 * USD as i64)
        );
    }

    #[test]
    fn a_larger_fill_on_the_other_side_flips_the_position() {
        assert_eq!(
            apply_fill(HALF, 30_000 * USD, -3 * HALF, P62, 8),
            filled(-2 * HALF, 62_000 * USD, 1_000 * USD as i64)
        );
    }

    #[test]
    fn a_fill_rounds_against_the_account() {
        // 3 units at 0.5 micro-dollars each: a buyer pays 2, a seller gets 1.
        assert_eq!(apply_fill(0, 0, 3, 50, 2), filled(3, 2, 0));
        assert_eq!(apply_fill(0, 0, -3, 50, 2), filled(-3, 1, 0));
        // Closing 1 of 3 units that cost 2: its share of the cost rounds up
        // to 1 and the sale pays 0.
        assert_eq!(apply_fill(3, 2, -1, 50, 2), filled(2, 1, -1));
        // Opening and closing at one price never makes money.
        let open = apply_fill(0, 0, 3, 50, 2).unwrap();
        let shut = apply_fill(open.size, open.entry_notional, -3, 50, 2).unwrap();
        assert_eq!(
            shut,
            Filled {
                size: 0,
                entry_notional: 0,
                realized: -1
            }
        );
    }

    #[test]
    fn a_fill_that_does_not_fit_is_an_error() {
        assert_eq!(apply_fill(i64::MAX, 0, 1, P60, 8), Err(MathError::Overflow));
        assert_eq!(apply_fill(0, 0, i64::MAX, P60, 8), Err(MathError::Overflow));
        assert_eq!(apply_fill(0, 0, i64::MIN, 1, 0), Err(MathError::Overflow));
        assert_eq!(apply_fill(-1, 1, -i64::MAX, 1, 0), Err(MathError::Overflow));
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
