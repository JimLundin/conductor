use agents::{
    Credential, CredentialForm, Field, FieldKind, ModelId, ProviderInfo,
};

use crate::prelude::*;

const PROVIDER: &str = "provider";
const NAME: &str = "name";
const BASE_URL: &str = "base_url";
const MODEL: &str = "model";
const KEY: &str = "key";

const API_KEY: &str = "api_key";
const ACCOUNT_LABEL: &str = "account_label";

#[derive(Clone, PartialEq, Eq)]
pub enum CodexCredential {
    ApiKey {
        key: String,
    },
    Provider {
        name: String,
        base_url: String,
        key: String,
        model: String,
    },
}

impl core::fmt::Debug for CodexCredential {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::ApiKey { .. } => f.write_str("ApiKey"),
            Self::Provider { .. } => write!(f, "Provider"),
        }
    }
}

#[must_use]
pub fn info() -> ProviderInfo {
    ProviderInfo {
        label: String::from("Codex"),
        note: Some(String::from(
            "Codex runs commands and edits files in this folder and in /tmp without asking. It asks before writing anywhere else, changing .git, or using the network.",
        )),
        credentials: Vec::from([
            CredentialForm {
                setup_sign_in: None,
                kind: String::from(PROVIDER),
                label: String::from("Model provider"),
                fields: Vec::from([
                    field(NAME, "Provider name", FieldKind::Text, "Gateway"),
                    field(
                        BASE_URL,
                        "Base URL",
                        FieldKind::Url,
                        "https://gateway.example.com/v1",
                    ),
                    field(MODEL, "Model", FieldKind::Text, "gpt-6"),
                    field(KEY, "Key", FieldKind::Secret, ""),
                ]),
                account: String::from(BASE_URL),
            },
            CredentialForm {
                setup_sign_in: None,
                kind: String::from(API_KEY),
                label: String::from("OpenAI API key"),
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
pub fn account(auth: &str) -> Option<String> {
    let kept = serde_json::from_str::<serde_json::Value>(auth).ok()?;
    let tokens = kept.get("tokens")?;
    let reported_email = tokens
        .get("id_token")
        .and_then(serde_json::Value::as_str)
        .and_then(|token| token.split('.').nth(1))
        .and_then(|claims| {
            data_encoding::BASE64URL_NOPAD
                .decode(claims.trim_end_matches('=').as_bytes())
                .ok()
        })
        .and_then(|claims| {
            serde_json::from_slice::<serde_json::Value>(&claims).ok()
        })
        .and_then(|claims| {
            claims
                .get("email")
                .and_then(serde_json::Value::as_str)
                .map(String::from)
        });
    reported_email
        .filter(|email| !email.is_empty())
        .or_else(|| {
            tokens
                .get("account_id")
                .and_then(serde_json::Value::as_str)
                .map(String::from)
        })
        .filter(|account| !account.is_empty())
}

pub fn credential(credential: &Credential) -> Result<CodexCredential, String> {
    info().check(credential)?;
    if credential.kind == API_KEY {
        return Ok(CodexCredential::ApiKey {
            key: String::from(credential.value(KEY)),
        });
    }
    Ok(CodexCredential::Provider {
        name: String::from(credential.value(NAME)),
        base_url: String::from(credential.value(BASE_URL)),
        key: String::from(credential.value(KEY)),
        model: String::from(credential.value(MODEL)),
    })
}

#[must_use]
pub fn default_model(credential: &CodexCredential) -> Option<ModelId> {
    match credential {
        CodexCredential::Provider { model, .. } => Some(ModelId(model.clone())),
        CodexCredential::ApiKey { .. } => None,
    }
}

#[cfg(test)]
mod tests;
