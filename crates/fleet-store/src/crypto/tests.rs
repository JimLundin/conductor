use anyhow::Context;
use host::fleet::{HostEntry, Identity, Role, Snapshot};
use iroh_base::SecretKey;

use super::{open, sign_identity, sign_payload};

fn key() -> SecretKey {
    SecretKey::from_bytes(&[3; 32])
}

fn changed(payload: &[u8], from: &[u8], to: u8) -> anyhow::Result<Vec<u8>> {
    let at = payload
        .windows(from.len())
        .position(|bytes| bytes == from)
        .context("the payload holds the text")?;
    let mut changed = payload.to_vec();
    *changed.get_mut(at).context("in range")? = to;
    Ok(changed)
}

#[test]
fn a_browser_certificate_verifies_over_the_json_it_was_signed_as()
-> anyhow::Result<()> {
    let identity = Identity {
        fleet: [1; 32],
        device: [2; 32],
        name: String::from("phone"),
        role: Role::Owner,
    };
    let certificate = sign_identity(&key(), &identity)?;
    let ones = ["1"; 32].join(",");
    let twos = ["2"; 32].join(",");
    assert_eq!(
        String::from_utf8(certificate.payload.clone())?,
        format!(
            r#"{{"fleet":[{ones}],"device":[{twos}],"name":"phone","role":"Owner"}}"#
        )
    );
    assert_eq!(open(key().public(), &certificate)?, identity);

    let mut renamed = certificate.clone();
    renamed.payload = changed(&certificate.payload, b"phone", b'P')?;
    assert_eq!(
        open(key().public(), &renamed).map_err(|error| error.to_string()),
        Err(String::from("the signature does not verify"))
    );
    let mut spaced = certificate.clone();
    spaced.payload = b" ".iter().chain(&certificate.payload).copied().collect();
    assert!(open(key().public(), &spaced).is_err());
    let other = SecretKey::from_bytes(&[4; 32]).public();
    assert!(open(other, &certificate).is_err());
    Ok(())
}

#[test]
fn a_fleet_snapshot_verifies_over_the_json_it_was_signed_as()
-> anyhow::Result<()> {
    let snapshot = Snapshot {
        fleet: [1; 32],
        root: [2; 32],
        version: 7,
        hosts: Vec::from([HostEntry {
            node: [2; 32],
            name: String::from("desk"),
            relay: String::from("https://relay.example/"),
            added_at: 9,
        }]),
        revoked: Vec::new(),
    };
    let signed = sign_payload(&key(), &snapshot)?;
    assert_eq!(open(key().public(), &signed)?, snapshot);
    let mut renamed = signed.clone();
    renamed.payload = changed(&signed.payload, b"desk", b'D')?;
    assert_eq!(
        open(key().public(), &renamed).map_err(|error| error.to_string()),
        Err(String::from("the signature does not verify"))
    );
    let certificate = sign_identity(
        &key(),
        &Identity {
            fleet: [1; 32],
            device: [2; 32],
            name: String::from("desk"),
            role: Role::Host,
        },
    )?;
    let mut posing = signed;
    posing.signature = certificate.signature;
    assert!(open(key().public(), &posing).is_err());
    Ok(())
}

#[test]
fn a_configuration_signed_in_the_previous_context_does_not_verify()
-> anyhow::Result<()> {
    let config = host::fleet::Configuration {
        snapshot: Snapshot {
            fleet: [1; 32],
            root: [2; 32],
            version: 1,
            hosts: Vec::new(),
            revoked: Vec::new(),
        },
        instances: host::registry::Roster::default(),
        project_credentials: std::collections::BTreeMap::new(),
    };
    let mut signed = super::sign_config(&key(), config)?;
    super::verify_config(key().public(), &signed)?;
    signed.signature = super::sign(
        &key(),
        b"conductor fleet configuration v4",
        &signed.config,
    )?;
    assert!(super::verify_config(key().public(), &signed).is_err());
    Ok(())
}

#[test]
fn previous_fleet_store_context_is_rejected() -> anyhow::Result<()> {
    let key = [17; 32];
    let old = super::encrypt(&key, b"conductor fleet local store v4", &[7])?;
    assert!(super::unseal::<u8>(&key, &old).is_err());
    assert_eq!(super::unseal::<u8>(&key, &super::seal(&key, &7u8)?)?, 7);
    Ok(())
}

#[test]
fn previous_fleet_backup_context_is_rejected() -> anyhow::Result<()> {
    let binary = std::env::current_exe()?;
    let directory =
        tempfile::tempdir_in(binary.parent().context("test binary parent")?)?;
    let path = directory.path().join("backup");
    let phrase = b"synthetic test passphrase";
    let salt = [18; 16];
    let key = super::backup_key(phrase, &salt)?;
    let old = super::encrypt(&key, b"conductor fleet root backup v4", &[7])?;
    std::fs::write(&path, salt.into_iter().chain(old).collect::<Vec<_>>())?;
    assert!(super::recover::<u8>(&path, phrase).is_err());
    let current = directory.path().join("current-backup");
    std::fs::write(&current, super::backup(phrase, &7u8)?)?;
    assert_eq!(super::recover::<u8>(&current, phrase)?, 7);
    Ok(())
}
