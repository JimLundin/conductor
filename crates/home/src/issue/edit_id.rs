use alloc::string::String;
use core::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use ulid::Ulid;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, JsonSchema,
)]
pub struct EditId(#[schemars(with = "String")] pub u128);

impl EditId {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let id = Ulid::from_string(text).ok()?;
        let mut buffer = [0; ulid::ULID_LEN];
        id.array_to_str(&mut buffer)
            .eq_ignore_ascii_case(text)
            .then_some(Self(id.0))
    }
}

impl fmt::Display for EditId {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ulid(self.0).fmt(out)
    }
}

impl Serialize for EditId {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        if out.is_human_readable() {
            out.collect_str(self)
        } else {
            self.0.serialize(out)
        }
    }
}

impl<'de> Deserialize<'de> for EditId {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        if input.is_human_readable() {
            let text = String::deserialize(input)?;
            Self::parse(&text).ok_or_else(|| {
                de::Error::invalid_value(de::Unexpected::Str(&text), &"a ULID")
            })
        } else {
            u128::deserialize(input).map(Self)
        }
    }
}

#[cfg(test)]
mod tests;
