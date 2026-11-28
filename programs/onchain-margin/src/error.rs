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
