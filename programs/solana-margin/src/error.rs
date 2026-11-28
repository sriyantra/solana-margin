use anchor_lang::prelude::*;

use crate::math::MathError;

#[error_code]
pub enum ErrorCode {
    #[msg("A number did not fit")]
    Overflow,
    #[msg("An asset has more decimals than the program supports")]
    BadDecimals,
    #[msg("A rate is out of range")]
    BadRate,
    #[msg("A price must be above zero")]
    BadPrice,
    #[msg("The price age limit must be above zero")]
    BadPriceAge,
    #[msg("The table is full")]
    TableFull,
    #[msg("No collateral or market is listed at this index")]
    BadIndex,
    #[msg("The amount must be above zero")]
    BadAmount,
    #[msg("This vault does not hold the collateral at this index")]
    WrongVault,
    #[msg("The account does not hold this much collateral")]
    InsufficientCollateral,
    #[msg("A price feed is missing from the instruction")]
    MissingFeed,
    #[msg("A price feed is not the one the exchange lists")]
    WrongFeed,
    #[msg("A price is older than the exchange allows")]
    StalePrice,
    #[msg("The size must not be zero")]
    BadSize,
    #[msg("The action would leave equity below initial margin")]
    BelowInitialMargin,
    #[msg("The account is not below maintenance margin")]
    NotLiquidatable,
    #[msg("An account cannot liquidate itself")]
    SelfLiquidation,
}

impl From<MathError> for ErrorCode {
    fn from(error: MathError) -> Self {
        match error {
            MathError::Overflow => ErrorCode::Overflow,
            MathError::BadDecimals => ErrorCode::BadDecimals,
            MathError::BadRate => ErrorCode::BadRate,
        }
    }
}

impl From<MathError> for Error {
    fn from(error: MathError) -> Self {
        ErrorCode::from(error).into()
    }
}
