use alloc::vec::Vec;

use super::{Reply, Request, SignedConfiguration};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub trait Frame: Serialize + DeserializeOwned {}

impl Frame for Request {}

impl Frame for Reply {}

impl Frame for SignedConfiguration {}

pub fn encode<T: Frame>(msg: &T) -> Result<Vec<u8>, postcard::Error> {
    postcard::to_allocvec(msg)
}

pub fn decode<T: Frame>(body: &[u8]) -> Result<T, postcard::Error> {
    postcard::from_bytes(body)
}

#[cfg(test)]
mod tests;
