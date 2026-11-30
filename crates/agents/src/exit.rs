use crate::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    Status(String),
    Unknown(String),
}

impl Exit {
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Status(status) => status.clone(),
            Self::Unknown(error) => format!("unknown exit ({error})"),
        }
    }
}

#[cfg(test)]
mod tests;
