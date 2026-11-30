use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use data_encoding::{BASE64URL_NOPAD, HEXLOWER};
use host::log::{FreshRequest, HostSeq};
use host::push::{Devices, Registration};
use host::push::{PushCommand, PushResult, PushSubscription};
use host::session::SessionId;
use sad_web_push::{
    ContentEncoding, HyperWebPushClient, PartialVapidSignatureBuilder,
    SubscriptionInfo, VapidSignatureBuilder, WebPushClient, WebPushError,
    WebPushMessage, WebPushMessageBuilder,
};
use serde::Serialize;
use tokio::sync::{Mutex, broadcast};

use crate::log::Log;

const TTL: u32 = 300;
const SEND_WINDOW: Duration = Duration::from_secs(8);

#[derive(Clone)]
pub struct Push {
    inner: Arc<Sender>,
}

impl fmt::Debug for Push {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str("Push")
    }
}

struct Sender {
    host: String,
    signing_key: PartialVapidSignatureBuilder,
    client: HyperWebPushClient,
    path: PathBuf,
    devices: Mutex<Devices>,
}

impl Push {
    pub(super) async fn open(
        dir: &Path,
        endpoint_id: &[u8; 32],
        log: &Log,
    ) -> anyhow::Result<Self> {
        let key = crate::load_or_create_secret(dir, "vapid.key")?;
        let signing_key = VapidSignatureBuilder::from_base64_no_sub(
            &BASE64URL_NOPAD.encode(&key),
        )?;
        let path = dir.join("push-subscriptions");
        let devices = load_devices(&path)?;
        let inner = Arc::new(Sender {
            host: HEXLOWER.encode(endpoint_id),
            signing_key,
            client: HyperWebPushClient::new()?,
            path,
            devices: Mutex::new(devices),
        });
        let live = log.follow_requests().await?;
        tokio::spawn(deliver(Arc::clone(&inner), live));
        Ok(Self { inner })
    }

    pub(super) async fn command(&self, command: PushCommand) -> PushResult {
        match command {
            PushCommand::PublicKey => PushResult::PublicKey(
                BASE64URL_NOPAD
                    .encode(&self.inner.signing_key.get_public_key()),
            ),
            PushCommand::Register(subscription) => {
                if self.inner.register(subscription).await {
                    PushResult::Accepted
                } else {
                    PushResult::Unavailable
                }
            }
        }
    }
}

impl Sender {
    async fn register(&self, subscription: PushSubscription) -> bool {
        let mut devices = self.devices.lock().await;
        match host::push::register(&devices, subscription) {
            Registration::Rejected => false,
            Registration::Unchanged => true,
            Registration::Updated(updated) => {
                self.update(&mut devices, updated)
            }
        }
    }

    async fn forget_expired(&self, subscription: &PushSubscription) {
        let mut devices = self.devices.lock().await;
        if devices.get(&subscription.endpoint) == Some(subscription) {
            let mut updated = devices.clone();
            updated.remove(&subscription.endpoint);
            self.update(&mut devices, updated);
        }
        drop(devices);
    }

    fn update(&self, devices: &mut Devices, updated: Devices) -> bool {
        let saved = postcard::to_stdvec(&updated)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| {
                save_devices(&self.path, &bytes).map_err(Into::into)
            });
        if saved.is_err() {
            tracing::warn!("could not save Web Push subscriptions");
            return false;
        }
        *devices = updated;
        true
    }

    async fn notify(
        &self,
        notice: &Notice<'_>,
        subscription: PushSubscription,
    ) {
        let subscription_info = SubscriptionInfo::new(
            subscription.endpoint.as_str(),
            subscription.p256dh.as_str(),
            subscription.auth.as_str(),
        );
        let Ok(message) =
            push_message(&self.signing_key, &subscription_info, notice)
        else {
            tracing::warn!("could not build a Web Push message");
            return;
        };
        match tokio::time::timeout(SEND_WINDOW, self.client.send(message)).await
        {
            Ok(Ok(())) => {}
            Ok(Err(
                WebPushError::EndpointNotValid(_)
                | WebPushError::EndpointNotFound(_),
            )) => {
                self.forget_expired(&subscription).await;
            }
            _ => tracing::warn!("could not deliver a Web Push message"),
        }
    }
}

fn load_devices(path: &Path) -> anyhow::Result<Devices> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(postcard::from_bytes(&bytes)?),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Devices::new()),
        Err(error) => Err(error.into()),
    }
}

fn save_devices(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let next = path.with_extension("new");
    crate::write_private(&next, contents)?;
    std::fs::rename(next, path)?;
    if let Some(dir) = path.parent() {
        crate::sync_dir(dir)?;
    }
    Ok(())
}

#[derive(Serialize)]
struct Notice<'a> {
    host: &'a str,
    session: SessionId,
    event: HostSeq,
    expires: u64,
}

impl<'a> Notice<'a> {
    fn from_request(host: &'a str, request: FreshRequest, now: u64) -> Self {
        Self {
            host,
            session: request.session,
            event: request.seq,
            expires: now.saturating_add(u64::from(TTL)),
        }
    }
}

async fn deliver(
    sender: Arc<Sender>,
    mut live: broadcast::Receiver<FreshRequest>,
) {
    loop {
        match live.recv().await {
            Ok(request) => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |time| time.as_secs());
                let notice = Notice::from_request(&sender.host, request, now);
                let devices = sender.devices.lock().await.clone();
                let _ = n0_future::join_all(
                    devices
                        .into_values()
                        .map(|device| sender.notify(&notice, device)),
                )
                .await;
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {
                tracing::warn!("Web Push missed live requests");
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

fn push_message(
    key: &PartialVapidSignatureBuilder,
    subscription: &SubscriptionInfo,
    notice: &Notice<'_>,
) -> anyhow::Result<WebPushMessage> {
    let mut vapid = key.clone().add_sub_info(subscription);
    vapid.add_claim("sub", "https://jimlundin.github.io/conductor/");
    let bytes = serde_json::to_vec(notice)?;
    let mut builder = WebPushMessageBuilder::new(subscription);
    builder.set_ttl(TTL);
    builder.set_topic(notice.session.to_string());
    builder.set_payload(ContentEncoding::Aes128Gcm, &bytes);
    builder.set_vapid_signature(vapid.build()?);
    Ok(builder.build()?)
}

#[cfg(test)]
mod tests;
