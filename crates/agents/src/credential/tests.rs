use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Account, Auth};
use super::{Credential, CredentialForm, Field, FieldKind, ProviderInfo};

fn field(id: &str, kind: FieldKind, required: bool) -> Field {
    Field {
        id: String::from(id),
        label: String::from(id),
        kind,
        placeholder: String::new(),
        required,
    }
}

fn info() -> ProviderInfo {
    ProviderInfo {
        label: String::from("Agent"),
        note: None,
        credentials: Vec::from([CredentialForm {
            kind: String::from("gateway"),
            label: String::from("Gateway"),
            fields: Vec::from([
                field("url", FieldKind::Url, true),
                field("token", FieldKind::Secret, true),
                field("label", FieldKind::Text, false),
            ]),
            account: String::from("url"),
            setup_sign_in: None,
        }]),
    }
}

fn credential(kind: &str, values: &[(&str, &str)]) -> Credential {
    Credential {
        kind: String::from(kind),
        values: values
            .iter()
            .map(|(id, value)| (String::from(*id), String::from(*value)))
            .collect::<BTreeMap<String, String>>(),
    }
}

#[test]
fn a_credential_fills_its_kind_s_form() {
    let checked = [
        credential(
            "gateway",
            &[("url", "https://g.example/v1"), ("token", "t")],
        ),
        credential("key", &[("url", "https://g.example"), ("token", "t")]),
        credential("gateway", &[("url", "https://g.example"), ("token", "")]),
        credential(
            "gateway",
            &[("url", "https://g.example"), ("token", "t"), ("extra", "x")],
        ),
    ]
    .map(|credential| info().check(&credential));
    assert_eq!(
        checked,
        [
            Ok(()),
            Err(String::from(r#"Agent takes no "key" credential"#)),
            Err(String::from("token is required")),
            Err(String::from(r#"Gateway has no field "extra""#)),
        ]
    );
}

#[test]
fn a_credential_signs_in_as_its_form_s_account_field() {
    assert_eq!(
        [
            credential(
                "gateway",
                &[("url", "https://g.example"), ("token", "t")],
            ),
            credential("gateway", &[("url", ""), ("token", "t")]),
        ]
        .map(|credential| info().account(&credential)),
        [
            Ok(Account::Named(String::from("https://g.example"))),
            Err(String::from("url is required")),
        ]
    );
}

#[test]
fn a_url_field_may_not_hide_a_secret() {
    let url = field("Base URL", FieldKind::Url, true);
    let checked = [
        "https://gateway.example/v1",
        "https://user:pw@gateway.example",
        "https://gateway.example/?key=1",
        "https://gateway.example/#k",
        "ftp://gateway.example",
        "gateway.example",
    ]
    .map(|value| url.check(value));
    let hidden = Err(String::from(
        "Base URL may not carry a user, a password, a query or a fragment",
    ));
    assert_eq!(
        checked,
        [
            Ok(()),
            hidden.clone(),
            hidden.clone(),
            hidden,
            Err(String::from("Base URL must be http or https")),
            Err(String::from("Base URL: relative URL without a base")),
        ]
    );
    assert_eq!(field("optional", FieldKind::Url, false).check(""), Ok(()));
}

#[test]
fn welcome_shows_a_credential_s_kind_and_url_and_debug_no_value() {
    let stored = credential(
        "gateway",
        &[("url", "https://g.example"), ("token", "secret-token")],
    );
    assert_eq!(
        info().auth(&stored),
        Auth::Stored {
            kind: String::from("gateway"),
            url: Some(String::from("https://g.example")),
        }
    );
    assert_eq!(
        alloc::format!("{stored:?}"),
        r#"Credential { kind: "gateway", .. }"#
    );
}
#[test]
fn account_metadata_cannot_name_a_secret_or_ambiguous_field() {
    let mut provider = info();
    let stored = credential(
        "gateway",
        &[("url", "https://g.example"), ("token", "synthetic token")],
    );
    provider.credentials[0].account = String::from("token");
    assert!(provider.account(&stored).is_err());
    provider.credentials[0].account = String::from("url");
    provider.credentials[0]
        .fields
        .push(field("url", FieldKind::Secret, false));
    assert!(provider.account(&stored).is_err());
    assert!(matches!(
        provider.auth(&stored),
        Auth::Stored { url: None, .. }
    ));
}

#[test]
fn a_form_upgrade_revalidates_a_stored_value_before_displaying_it() {
    let mut provider = info();
    provider.credentials[0].fields[0].kind = FieldKind::Secret;
    let old = credential(
        "gateway",
        &[
            (
                "url",
                "https://synthetic:token@g.example/v1?q=hidden#hidden",
            ),
            ("token", "required"),
        ],
    );
    assert!(provider.check(&old).is_ok());
    provider.credentials[0].fields[0].kind = FieldKind::Url;
    assert!(matches!(
        provider.auth(&old),
        Auth::Stored { url: None, .. }
    ));
}
