use agents::{Failure, HomeKind, Pick, SignIn, Word};

use crate::login;
use crate::prelude::*;

#[must_use]
pub fn sign_in() -> SignIn {
    SignIn {
        run: login(HomeKind::Private),
        link: Pick {
            after: String::from("Open this link"),
            word: Word::Link,
        },
        code: Some(Pick {
            after: String::from("one-time code"),
            word: Word::Code,
        }),
        paste: false,
        failures: Vec::from([
            Failure {
                says: String::from("device code login is not enabled"),
                means: String::from(
                    "Open ChatGPT Settings ? Security, enable device code authorization for Codex, then try again. If the setting is unavailable, you can use an OpenAI API key on this host.",
                ),
            },
            Failure {
                says: String::from("timed out"),
                means: String::from(
                    "The one-time code expired before the sign-in finished. Sign in again for a new one.",
                ),
            },
        ]),
    }
}

#[cfg(test)]
mod tests;
