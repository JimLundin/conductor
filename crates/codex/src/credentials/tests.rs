use agents::Credential;

use super::{CodexCredential, account, credential, info};

fn provider(kind: &str) -> Credential {
    Credential {
        kind: String::from(kind),
        values: [
            ("name", "Gateway"),
            ("base_url", "https://g.example/v1"),
            ("model", "gpt-6"),
            ("key", "k"),
        ]
        .map(|(id, value)| (String::from(id), String::from(value)))
        .into(),
    }
}

#[test]
fn only_a_populated_email_takes_precedence_over_the_account_id() {
    for (claims, expected) in [
        (r#"{"email":""}"#, "acct-1"),
        ("{}", "acct-1"),
        (r#"{"email":"owner@example.com"}"#, "owner@example.com"),
    ] {
        let encoded_claims =
            data_encoding::BASE64URL_NOPAD.encode(claims.as_bytes());
        let auth = format!(
            r#"{{"tokens":{{"id_token":"e30.{encoded_claims}.sig","account_id":"acct-1"}}}}"#
        );
        assert_eq!(account(&auth).as_deref(), Some(expected));
    }
}

#[test]
fn a_chatgpt_sign_in_is_its_id_token_s_email_else_its_account_id() {
    let claims = data_encoding::BASE64URL_NOPAD
        .encode(br#"{"email":"me@example.com","sub":"x"}"#);
    let signed = format!(
        r#"{{"tokens":{{"id_token":"e30.{claims}.sig","account_id":"acct-1"}}}}"#
    );
    assert_eq!(
        [
            signed.as_str(),
            r#"{"tokens":{"id_token":"bad","account_id":"acct-1"}}"#,
            r#"{"auth_mode":"apikey","OPENAI_API_KEY":"sk-x"}"#,
            "not json",
        ]
        .map(account),
        [
            Some(String::from("me@example.com")),
            Some(String::from("acct-1")),
            None,
            None,
        ]
    );
}

#[test]
fn the_provider_form_s_values_are_codex_s_model_provider() {
    let stored = provider("provider");
    assert_eq!(
        (
            credential(&stored),
            credential(&provider("gateway")),
            info().check(&stored),
        ),
        (
            Ok(CodexCredential::Provider {
                name: String::from("Gateway"),
                base_url: String::from("https://g.example/v1"),
                key: String::from("k"),
                model: String::from("gpt-6"),
            }),
            Err(String::from(r#"Codex takes no "gateway" credential"#)),
            Ok(()),
        )
    );
}
#[test]
fn a_direct_key_names_the_public_label_and_keeps_the_key_private() {
    let stored = Credential {
        kind: String::from("api_key"),
        values: [("account_label", "Work"), ("key", "synthetic-api-key")]
            .map(|(id, value)| (String::from(id), String::from(value)))
            .into(),
    };
    assert_eq!(
        credential(&stored),
        Ok(CodexCredential::ApiKey {
            key: String::from("synthetic-api-key")
        })
    );
    assert_eq!(
        info().account(&stored),
        Ok(agents::Account::Named(String::from("Work")))
    );
    assert_eq!(
        info().auth(&stored),
        agents::Auth::Stored {
            kind: String::from("api_key"),
            url: None
        }
    );
    assert_eq!(format!("{:?}", credential(&stored)), "Ok(ApiKey)");
}

#[test]
fn a_credential_shows_only_its_kind_when_logged() {
    let provider = CodexCredential::Provider {
        name: String::from("Gateway"),
        base_url: String::from("https://g.example/v1"),
        key: String::from("secret-key"),
        model: String::from("gpt-6"),
    };
    assert_eq!(format!("{provider:?}"), "Provider");
}
