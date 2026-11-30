use alloc::vec::Vec;

use serde::Serialize;
use serde::de::DeserializeOwned;

pub trait Frame: Serialize + DeserializeOwned {}

impl Frame for crate::Open {}

impl Frame for crate::HelloReply {}

impl Frame for crate::CommandResult {}

impl Frame for crate::Feed {}

pub fn encode<T: Frame>(msg: &T) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(msg)
}

pub fn decode<T: Frame>(body: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice(body)
}

#[cfg(test)]
mod tests;
