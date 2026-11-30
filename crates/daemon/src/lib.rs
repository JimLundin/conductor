#![feature(context_ext, local_waker)]

mod credentials;
pub mod fleet;
mod home;
mod log;
mod push;
mod registry;
mod serve;
mod session;
mod sign_in;
mod start;
mod storage;
mod workspace;

pub use home::clone_of as home_checkout;
pub use start::{HostOptions, Hosted, Hosting, Plugins, login, serve, start};
pub use workspace::Workspaces;

use std::io::{ErrorKind, Write};
use std::path::Path;

use anyhow::Context;
use host::Note;
use host::log::Epoch;
use host::secret::Secret;
use iroh::SecretKey;
use link::AuthToken;
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, thiserror::Error)]
#[error("the actor has stopped")]
pub(crate) struct Stopped {}

async fn ask<Msg, T>(
    inbox: &mpsc::Sender<Msg>,
    build: impl FnOnce(oneshot::Sender<T>) -> Msg,
) -> Result<T, Stopped> {
    let (reply, answer) = oneshot::channel();
    inbox.send(build(reply)).await.map_err(|_| Stopped {})?;
    answer.await.map_err(|_| Stopped {})
}

fn load_or_create_key(data_dir: &Path) -> anyhow::Result<SecretKey> {
    Ok(SecretKey::from_bytes(&load_or_create_secret(
        data_dir,
        fleet_store::HOST_KEY,
    )?))
}

fn load_or_create_token(data_dir: &Path) -> anyhow::Result<AuthToken> {
    let secret = load_or_create_secret(data_dir, "auth.key")?;
    let (bytes, _) = secret
        .split_at_checked(16)
        .context("a token has 16 bytes")?;
    Ok(AuthToken::from_bytes(bytes.try_into()?))
}

fn load_or_create_secret(
    data_dir: &Path,
    name: &str,
) -> anyhow::Result<[u8; 32]> {
    let path = data_dir.join(name);
    let text = read_if_exists(&path)
        .with_context(|| format!("reading {}", path.display()))?;
    match host::secret::stored(text.as_deref()) {
        Secret::Key(key) => Ok(key),
        Secret::Malformed => Err(anyhow::Error::msg(format!(
            "{} is not 64 hex digits",
            path.display()
        ))),
        Secret::Missing => create_secret(data_dir, name, &path),
    }
}

fn create_secret(
    data_dir: &Path,
    name: &str,
    path: &Path,
) -> anyhow::Result<[u8; 32]> {
    let key = random_key()?;
    std::fs::create_dir_all(data_dir)?;
    let contents = data_encoding::HEXLOWER.encode(&key);
    let linked = with_private_file(data_dir, contents.as_bytes(), |next| {
        link_new(next, path)
    });
    if linked.with_context(|| format!("creating {}", path.display()))? {
        sync_dir(data_dir)
            .with_context(|| format!("syncing {}", data_dir.display()))?;
        Ok(key)
    } else {
        load_or_create_secret(data_dir, name)
    }
}

fn read_if_exists(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn link_new(original: &Path, link: &Path) -> std::io::Result<bool> {
    match std::fs::hard_link(original, link) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err),
    }
}

fn write_private(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or(ErrorKind::InvalidInput)?;
    with_private_file(dir, contents, |next| std::fs::rename(next, path))?;
    sync_dir(dir)
}

fn with_private_file<T>(
    dir: &Path,
    contents: &[u8],
    publish: impl FnOnce(&Path) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let nonce = getrandom::u64().map_err(std::io::Error::other)?;
    let next = dir.join(format!(".credential-{nonce:016x}.new"));
    let mut file = private_options().open(&next)?;
    let written = file.write_all(contents).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| publish(&next));
    let _ = std::fs::remove_file(next);
    result
}

#[cfg(unix)]
fn private_options() -> std::fs::OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    options
}

#[cfg(not(unix))]
fn private_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    options
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

fn random_key() -> anyhow::Result<[u8; 32]> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).context("no random source")?;
    Ok(bytes)
}

fn random_epoch() -> anyhow::Result<Epoch> {
    Ok(Epoch(getrandom::u64().context("no random source")?))
}

fn log_note(note: &Note) {
    match note {
        Note::Ready {
            path,
            version,
            own,
            models,
        } => {
            tracing::info!(target: "host", %path, %version, ?own, models, "ready");
        }
        Note::Unavailable { reason } => {
            tracing::warn!(target: "host", %reason, "unavailable");
        }
        Note::NoModels { reason } => {
            tracing::warn!(target: "host", %reason, "the CLI listed no models");
        }
        Note::CredentialStored { instance } => {
            tracing::info!(target: "host", %instance, "stored a credential change");
        }
        Note::RefreshFailed { instance, reason } => {
            tracing::warn!(target: "host", %reason, %instance, "instance refresh failed");
        }
        Note::InstanceAdded { instance } => {
            tracing::info!(target: "host", %instance, "added an instance");
        }
        Note::InstanceRemoved { instance } => {
            tracing::info!(target: "host", %instance, "removed an instance");
        }
        Note::SignIn { instance, step } => {
            tracing::info!(target: "host", %instance, %step, "sign-in");
        }
    }
}

#[cfg(test)]
mod tests;
