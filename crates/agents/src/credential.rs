use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
)]
pub enum Account {
    Own,
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Auth {
    Stored { kind: String, url: Option<String> },
    SignedIn,
    Unmanaged,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema,
)]
pub enum FieldKind {
    Text,
    Url,
    Secret,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub kind: FieldKind,
    pub placeholder: String,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CredentialForm {
    pub kind: String,
    pub label: String,
    pub fields: Vec<Field>,
    pub account: String,
    pub setup_sign_in: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProviderInfo {
    pub label: String,
    pub note: Option<String>,
    pub credentials: Vec<CredentialForm>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Credential {
    pub kind: String,
    pub values: BTreeMap<String, String>,
}

impl core::fmt::Debug for Credential {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Credential")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl Credential {
    #[must_use]
    pub fn value(&self, id: &str) -> &str {
        self.values.get(id).map_or("", String::as_str)
    }
}

impl ProviderInfo {
    #[must_use]
    pub fn form(&self, kind: &str) -> Option<&CredentialForm> {
        self.credentials.iter().find(|form| form.kind == kind)
    }

    pub fn check(&self, credential: &Credential) -> Result<(), String> {
        self.form(&credential.kind)
            .ok_or_else(|| {
                format!(
                    "{} takes no {:?} credential",
                    self.label, credential.kind
                )
            })?
            .check(&credential.values)
    }

    pub fn account(&self, credential: &Credential) -> Result<Account, String> {
        self.check(credential)?;
        let form = self.form(&credential.kind).ok_or_else(|| {
            format!("{} takes no {:?} credential", self.label, credential.kind)
        })?;
        let mut fields =
            form.fields.iter().filter(|field| field.id == form.account);
        let field = fields
            .next()
            .filter(|field| field.kind != FieldKind::Secret);
        if field.is_none() || fields.next().is_some() {
            return Err(format!(
                "{} has no unambiguous public account field",
                form.label
            ));
        }
        let value = credential.value(&form.account).trim();
        if value.is_empty() {
            return Err(format!("{} names no account", form.label));
        }
        Ok(Account::Named(String::from(value)))
    }

    #[must_use]
    pub fn auth(&self, credential: &Credential) -> Auth {
        Auth::Stored {
            kind: credential.kind.clone(),
            url: self
                .form(&credential.kind)
                .and_then(|form| form.url(credential)),
        }
    }
}

impl CredentialForm {
    pub fn check(
        &self,
        values: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        values
            .keys()
            .find(|id| self.fields.iter().all(|field| &&field.id != id))
            .map_or(Ok(()), |id| {
                Err(format!("{} has no field {id:?}", self.label))
            })?;
        self.fields.iter().try_for_each(|field| {
            field.check(values.get(&field.id).map_or("", String::as_str))
        })
    }

    fn url(&self, credential: &Credential) -> Option<String> {
        self.fields
            .iter()
            .filter(|field| field.kind == FieldKind::Url)
            .find_map(|field| {
                let value = credential.value(&field.id);
                let unique = self
                    .fields
                    .iter()
                    .filter(|other| other.id == field.id)
                    .count()
                    == 1;
                (unique && !value.is_empty() && field.check(value).is_ok())
                    .then_some(value)
            })
            .map(String::from)
    }
}

impl Field {
    pub fn check(&self, value: &str) -> Result<(), String> {
        match (value.is_empty(), self.required, self.kind) {
            (true, true, _) => Err(format!("{} is required", self.label)),
            (false, _, FieldKind::Url) => self.plain_url(value),
            (true, false, _)
            | (false, _, FieldKind::Text | FieldKind::Secret) => Ok(()),
        }
    }

    fn plain_url(&self, value: &str) -> Result<(), String> {
        let url = url::Url::parse(value)
            .map_err(|err| format!("{}: {err}", self.label))?;
        match (
            url.scheme(),
            url.username(),
            url.password(),
            url.query(),
            url.fragment(),
        ) {
            ("http" | "https", "", None, None, None) => Ok(()),
            ("http" | "https", _, _, _, _) => Err(format!(
                "{} may not carry a user, a password, a query or a fragment",
                self.label
            )),
            (_, _, _, _, _) => {
                Err(format!("{} must be http or https", self.label))
            }
        }
    }
}

#[cfg(test)]
mod tests;
