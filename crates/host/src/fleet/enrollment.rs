use core::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

const TOKEN_LEN: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EnrollmentToken([u8; TOKEN_LEN]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("wrong enrollment token")]
pub struct WrongEnrollmentToken {}

impl EnrollmentToken {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; TOKEN_LEN]) -> Self {
        Self(bytes)
    }

    pub fn check(&self, expected: &Self) -> Result<(), WrongEnrollmentToken> {
        match self.0.as_slice().ct_eq(expected.0.as_slice()).unwrap_u8() {
            1 => Ok(()),
            _ => Err(WrongEnrollmentToken {}),
        }
    }
}

impl fmt::Debug for EnrollmentToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EnrollmentToken(..)")
    }
}

#[cfg(test)]
mod tests;
