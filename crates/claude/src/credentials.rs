use agents::{Credential, CredentialForm, Field, FieldKind, ProviderInfo};

use crate::prelude::*;

const GATEWAY: &str = "gateway";
const BASE_URL: &str = "base_url";
const TOKEN: &str = "token";

const API_KEY: &str = "api_key";
pub const SETUP_TOKEN: &str = "setup_token";
const ACCOUNT_LABEL: &str = "account_label";
const KEY: &str = "key";

#[derive(Clone, PartialEq, Eq)]
pub enum ClaudeCredential {
    ApiKey { key: String },
    SetupToken { token: String },
    Gateway { base_url: String, token: String },
}

impl core::fmt::Debug for ClaudeCredential {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::ApiKey { .. } => f.write_str("ApiKey"),
            Self::SetupToken { .. } => f.write_str("SetupToken"),
            Self::Gateway { .. } => write!(f, "Gateway"),
        }
    }
}

#[must_use]
pub fn setup_token_credential(
    account_label: String,
    token: String,
) -> Credential {
    Credential {
        kind: String::from(SETUP_TOKEN),
        values: [
            (String::from(ACCOUNT_LABEL), account_label),
            (String::from(TOKEN), token),
        ]
        .into(),
    }
}

#[must_use]
pub fn info() -> ProviderInfo {
    ProviderInfo {
        label: String::from("Claude Code"),
        note: None,
        credentials: Vec::from([
            CredentialForm {
                kind: String::from(GATEWAY),
                label: String::from("Gateway"),
                fields: Vec::from([
                    field(
                        BASE_URL,
                        "Gateway URL",
                        FieldKind::Url,
                        "https://gateway.example.com",
                    ),
                    field(TOKEN, "Token", FieldKind::Secret, ""),
                ]),
                account: String::from(BASE_URL),
                setup_sign_in: None,
            },
            CredentialForm {
                kind: String::from(API_KEY),
                setup_sign_in: None,
                label: String::from("Anthropic API key"),
                fields: Vec::from([
                    field(
                        ACCOUNT_LABEL,
                        "Public account label",
                        FieldKind::Text,
                        "Work",
                    ),
                    field(KEY, "API key", FieldKind::Secret, ""),
                ]),
                account: String::from(ACCOUNT_LABEL),
            },
            CredentialForm {
                kind: String::from(SETUP_TOKEN),
                setup_sign_in: Some(String::from("Sign in to create a token")),
                label: String::from("Claude setup token"),
                fields: Vec::from([
                    field(
                        ACCOUNT_LABEL,
                        "Public account label",
                        FieldKind::Text,
                        "Work",
                    ),
                    field(
                        TOKEN,
                        "Token from claude setup-token",
                        FieldKind::Secret,
                        "",
                    ),
                ]),
                account: String::from(ACCOUNT_LABEL),
            },
        ]),
    }
}

fn field(id: &str, label: &str, kind: FieldKind, placeholder: &str) -> Field {
    Field {
        id: String::from(id),
        label: String::from(label),
        kind,
        placeholder: String::from(placeholder),
        required: true,
    }
}

#[must_use]
pub fn account(status: &str) -> Option<String> {
    let printed = serde_json::from_str::<serde_json::Value>(status).ok()?;
    printed
        .get("email")
        .and_then(serde_json::Value::as_str)
        .filter(|email| !email.is_empty())
        .map(String::from)
}

pub fn credential(credential: &Credential) -> Result<ClaudeCredential, String> {
    info().check(credential)?;
    if credential.kind == API_KEY {
        return Ok(ClaudeCredential::ApiKey {
            key: String::from(credential.value(KEY)),
        });
    }
    if credential.kind == SETUP_TOKEN {
        return Ok(ClaudeCredential::SetupToken {
            token: String::from(credential.value(TOKEN)),
        });
    }
    Ok(ClaudeCredential::Gateway {
        base_url: String::from(credential.value(BASE_URL)),
        token: String::from(credential.value(TOKEN)),
    })
}

#[cfg(test)]
mod tests;
