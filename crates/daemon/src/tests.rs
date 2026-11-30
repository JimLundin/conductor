use super::{load_or_create_key, load_or_create_token};

fn scratch(label: &str) -> anyhow::Result<std::path::PathBuf> {
    let binary = std::env::current_exe()?;
    let root = binary.ancestors().nth(3).ok_or_else(|| {
        anyhow::anyhow!("the test binary is not in target/debug/deps")
    })?;
    let nonce = getrandom::u64()?;
    let dir = root
        .join("tmp")
        .join(format!("conductor-{label}-{nonce:016x}"));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn concurrent_initializers_return_the_installed_token() -> anyhow::Result<()> {
    let dir = scratch("token-race")?;
    let barrier = std::sync::Barrier::new(2);
    let (joined, second) = std::thread::scope(|scope| {
        let other = scope.spawn(|| {
            barrier.wait();
            load_or_create_token(&dir)
        });
        barrier.wait();
        let ours = load_or_create_token(&dir);
        (other.join(), ours)
    });
    let disk = load_or_create_token(&dir);
    std::fs::remove_dir_all(dir)?;
    let first =
        joined.map_err(|_| anyhow::anyhow!("initializer panicked"))??;
    let installed = disk?;
    assert!(first == installed && second? == installed);
    Ok(())
}

#[cfg(unix)]
#[test]
fn pairing_image_is_private_on_creation_and_replacement() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let dir = scratch("qr-mode")?;
    let path = dir.join("join-qr.svg");
    super::write_private(&path, b"first")?;
    let created = std::fs::metadata(&path)?.permissions().mode() & 0o777;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    super::write_private(&path, b"second")?;
    let replaced = std::fs::metadata(&path)?.permissions().mode() & 0o777;
    let contents = std::fs::read(path)?;
    std::fs::remove_dir_all(dir)?;
    assert_eq!(
        (created, replaced, contents.as_slice()),
        (0o600, 0o600, b"second".as_slice())
    );
    Ok(())
}

#[test]
fn ticket_token_is_created_once_then_reloaded()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir()
        .join(format!("orchestrator-token-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let first = load_or_create_token(&dir)?;
    assert_eq!(load_or_create_token(&dir)?, first);
    std::fs::write(dir.join("auth.key"), "not a key")?;
    assert_eq!(
        load_or_create_token(&dir)
            .err()
            .map(|_| String::from("refused")),
        Some(String::from("refused"))
    );
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn key_is_created_once_then_reloaded() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = std::env::temp_dir()
        .join(format!("orchestrator-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let first = load_or_create_key(&dir)?;
    let second = load_or_create_key(&dir)?;
    assert_eq!(first.public(), second.public());
    std::fs::write(dir.join("host.key"), "nope")?;
    assert_eq!(
        load_or_create_key(&dir).err().map(|err| err.to_string()),
        Some(format!(
            "{} is not 64 hex digits",
            dir.join("host.key").display()
        ))
    );
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
