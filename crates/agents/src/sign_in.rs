use core::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Invocation;
use crate::prelude::*;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SignInCode(pub String);

impl fmt::Debug for SignInCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SignInCode(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    pub run: Invocation,
    pub link: Pick,
    pub code: Option<Pick>,
    pub paste: bool,
    pub failures: Vec<Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub after: String,
    pub word: Word,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    Link,
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub says: String,
    pub means: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub link: String,
    pub code: Option<String>,
}

impl SignIn {
    #[must_use]
    pub fn shown(&self, lines: &[String]) -> Option<Shown> {
        let link = self.link.find(lines)?;
        let code = match &self.code {
            Some(pick) => Some(pick.find(lines)?),
            None => None,
        };
        Some(Shown { link, code })
    }

    #[must_use]
    pub fn failure(&self, line: &str) -> Option<&str> {
        self.failures
            .iter()
            .find(|failure| line.contains(failure.says.as_str()))
            .map(|failure| failure.means.as_str())
    }
}

impl Pick {
    #[must_use]
    pub fn find(&self, lines: &[String]) -> Option<String> {
        let start = lines
            .iter()
            .position(|line| line.contains(self.after.as_str()))?;
        let rest = lines.get(start..)?;
        rest.iter()
            .enumerate()
            .flat_map(|(at, line)| {
                let tail = match at {
                    0 => line
                        .split_once(self.after.as_str())
                        .map_or("", |(_, after)| after),
                    _ => line.as_str(),
                };
                tail.split_whitespace()
            })
            .find(|word| self.word.fits(word))
            .map(String::from)
    }
}

impl Word {
    fn fits(self, word: &str) -> bool {
        match self {
            Self::Link => word.strip_prefix("https://").is_some_and(|tail| {
                !tail.starts_with(['/', '\\', '?', '#'])
                    && url::Url::parse(word).is_ok()
            }),
            Self::Code => {
                word.len() >= 6
                    && word.bytes().any(|c| c.is_ascii_alphanumeric())
                    && word.chars().all(|c| {
                        c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'
                    })
            }
        }
    }
}

#[must_use]
pub fn plain(line: &str) -> String {
    let mut text = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            skip_escape(&mut chars);
        } else {
            text.push(c);
        }
    }
    text
}

fn skip_escape(chars: &mut core::str::Chars<'_>) {
    match chars.next() {
        Some('[') => {
            let _ = chars.find(|c| ('@'..='~').contains(c));
        }
        Some(']') => {
            let mut escape = false;
            for c in chars {
                if c == '\u{7}' || (escape && c == '\\') {
                    break;
                }
                escape = c == '\u{1b}';
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
