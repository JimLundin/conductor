use alloc::format;
use alloc::string::String;
use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;

use super::{AuthToken, Ticket};

const TOKEN: AuthToken = AuthToken::from_bytes([1; 16]);

fn ticket() -> Ticket {
    Ticket {
        host: core::array::from_fn(|i| if i == 0 { 0x58 } else { 0x66 }),
        relay: String::from("https://r.example/"),
        token: TOKEN,
    }
}

#[derive(Serialize)]
struct Example {
    ticket: Ticket,
    text: String,
}

#[test]
fn ticket_text_is_fragment_safe_base64url() {
    assert_eq!(
        ticket().to_text(),
        "AFhmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmAQEBAQEBAQEBAQEBAQEBAWh0dHBzOi8vci5leGFtcGxlLw"
    );
}

#[test]
fn the_worked_example_is_published_beside_link()
-> Result<(), Box<dyn std::error::Error>> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ticket.example.json");
    let example = serde_json::to_value(Example {
        ticket: ticket(),
        text: ticket().to_text(),
    })?;
    let published = serde_json::from_slice::<Value>(&std::fs::read(&path)?)?;
    assert_eq!(published, example);
    Ok(())
}

#[test]
fn token_hides_in_debug() {
    assert_eq!(format!("{:?}", AuthToken([1; 16])), "AuthToken(..)");
}
#[test]
fn only_the_same_token_checks() {
    assert!(TOKEN.check(&AuthToken::from_bytes([1; 16])).is_ok());
    assert!(TOKEN.check(&AuthToken::from_bytes([2; 16])).is_err());
}
