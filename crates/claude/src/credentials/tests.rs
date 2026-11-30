use agents::Credential;

use super::{ClaudeCredential, account, credential, info};

#[test]
fn a_subscription_s_account_is_its_email_and_a_key_names_none() {
    assert_eq!(
        [
            r#"{"loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty", "email": "me@example.com", "orgId": "o", "orgName": "Me", "subscriptionType": "max"}"#,
            r#"{"loggedIn": true, "authMethod": "api_key", "apiProvider": "firstParty", "apiKeySource": "ANTHROPIC_API_KEY"}"#,
            r#"{"loggedIn": false, "authMethod": "none", "apiProvider": "firstParty"}"#,
            "",
        ]
        .map(account),
        [Some(String::from("me@example.com")), None, None, None]
    );
}

fn gateway(kind: &str) -> Credential {
    Credential {
        kind: String::from(kind),
        values: [("base_url", "https://g.example"), ("token", "t")]
            .map(|(id, value)| (String::from(id), String::from(value)))
            .into(),
    }
}

#[test]
fn the_gateway_form_s_values_are_claude_s_gateway() {
    let stored = gateway("gateway");
    assert_eq!(
        (
            credential(&stored),
            credential(&gateway("key")),
            info().check(&stored),
        ),
        (
            Ok(ClaudeCredential::Gateway {
                base_url: String::from("https://g.example"),
                token: String::from("t"),
            }),
            Err(String::from(r#"Claude Code takes no "key" credential"#)),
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
        Ok(ClaudeCredential::ApiKey {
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
fn a_setup_token_is_a_write_only_credential_with_a_public_label() {
    let stored = Credential {
        kind: String::from("setup_token"),
        values: [
            ("account_label", "Work"),
            ("token", "synthetic-setup-token"),
        ]
        .map(|(id, value)| (String::from(id), String::from(value)))
        .into(),
    };
    assert_eq!(
        credential(&stored),
        Ok(ClaudeCredential::SetupToken {
            token: String::from("synthetic-setup-token"),
        })
    );
    assert_eq!(
        info().account(&stored),
        Ok(agents::Account::Named(String::from("Work")))
    );
    assert_eq!(format!("{:?}", credential(&stored)), "Ok(SetupToken)");
}

#[test]
fn a_credential_shows_only_its_kind_when_logged() {
    let gateway = ClaudeCredential::Gateway {
        base_url: String::from("https://g.example"),
        token: String::from("secret-token"),
    };
    assert_eq!(format!("{gateway:?}"), "Gateway");
}
