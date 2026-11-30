use agents::{Failure, HomeKind, Invocation, Pick, SignIn, Var, Word, plain};

use crate::login;
use crate::prelude::*;

#[must_use]
pub fn sign_in() -> SignIn {
    SignIn {
        run: login(HomeKind::Private),
        link: Pick {
            after: String::from("visit:"),
            word: Word::Link,
        },
        code: None,
        paste: true,
        failures: Vec::from([Failure {
            says: String::from("code wasn't accepted"),
            means: String::from(
                "Claude didn't accept that code. Sign in again to get a new one.",
            ),
        }]),
    }
}

const AUTHORIZATION: &str = "https://claude.com/cai/oauth/authorize?";

#[must_use]
pub fn setup_token_run() -> Invocation {
    let mut env = crate::cli(HomeKind::Private).env;
    env.extend(
        [
            "HOME",
            "USERPROFILE",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "TMPDIR",
            "TEMP",
            "TMP",
        ]
        .map(|name| Var::Home(String::from(name))),
    );
    env.extend([
        Var::set("BROWSER", "false"),
        Var::set("TERM", "xterm-256color"),
    ]);
    Invocation::of(env, &["setup-token"])
}

#[must_use]
pub fn setup_token_link(line: &str) -> Option<String> {
    let text = plain(line);
    text.split_ascii_whitespace().find_map(|word| {
        let query = word.strip_prefix(AUTHORIZATION)?;
        let parameters = |key: &str| {
            let mut values = query.split('&').filter_map(|part| {
                let (name, value) = part.split_once('=')?;
                (name == key).then_some(value)
            });
            let value = values.next()?;
            (!value.is_empty() && values.next().is_none()).then_some(value)
        };
        (query.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || b"-._~%+&=".contains(&byte)
        }) && query.split('&').all(|part| {
            part.split_once('=').is_some_and(|(name, _)| {
                !name.is_empty()
                    && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_')
            })
        }) && parameters("response_type") == Some("code")
            && parameters("code_challenge_method") == Some("S256")
            && parameters("code_challenge").is_some()
            && parameters("state").is_some()
            && parameters("redirect_uri")
                == Some("https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback"))
        .then(|| String::from(word))
    })
}

#[must_use]
pub fn setup_token_code(input: &str) -> Option<&str> {
    let code = input.trim();
    (!code.is_empty()
        && code.len() <= 1024
        && code.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || b"-_#=+/.%~".contains(&byte)
        }))
    .then_some(code)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLine(String);

impl TerminalLine {
    #[must_use]
    pub fn whole(bytes: &[u8]) -> Option<Self> {
        (bytes.last() == Some(&b'\n'))
            .then(|| Self(String::from_utf8_lossy(bytes).into_owned()))
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.0
    }
}

#[derive(Default)]
pub struct SetupTokenOutput {
    succeeded: bool,
}

impl SetupTokenOutput {
    #[must_use]
    pub fn line(&mut self, line: &TerminalLine) -> Option<String> {
        let text = plain(line.text());
        self.succeeded |= text
            .contains("Long-lived authentication token created successfully!");
        if !self.succeeded {
            return None;
        }
        text.split_ascii_whitespace().find_map(|word| {
            let (version, secret) =
                word.strip_prefix("sk-ant-oat")?.split_once('-')?;
            (!version.is_empty()
                && version.bytes().all(|byte| byte.is_ascii_digit())
                && secret.len() >= 20
                && secret.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || b"-_".contains(&byte)
                }))
            .then(|| String::from(word))
        })
    }
}

#[cfg(test)]
mod tests;
