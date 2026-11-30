use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use data_encoding::BASE64URL_NOPAD;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

const VERSION: u8 = 0;
const ID_LEN: usize = 32;
const TOKEN_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Ticket {
    pub host: [u8; ID_LEN],
    pub relay: String,
    pub token: AuthToken,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AuthToken([u8; TOKEN_LEN]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("wrong token")]
pub struct WrongToken {}

impl AuthToken {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; TOKEN_LEN]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn to_bytes(self) -> [u8; TOKEN_LEN] {
        self.0
    }

    pub fn check(&self, expected: &Self) -> Result<(), WrongToken> {
        match self.0.as_slice().ct_eq(expected.0.as_slice()).unwrap_u8() {
            1 => Ok(()),
            _ => Err(WrongToken {}),
        }
    }
}

impl fmt::Debug for AuthToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AuthToken(..)")
    }
}

impl Ticket {
    #[must_use]
    pub fn to_text(&self) -> String {
        let bytes = core::iter::once(VERSION)
            .chain(self.host)
            .chain(self.token.0)
            .chain(self.relay.bytes())
            .collect::<Vec<u8>>();
        BASE64URL_NOPAD.encode(&bytes)
    }
}

#[cfg(test)]
mod tests;
