use host::push::PushSubscription;
use host::session::{EventKind, RequestId};
use sad_web_push::{ContentEncoding, SubscriptionInfo, VapidSignatureBuilder};

use super::{
    Devices, FreshRequest, HostSeq, Log, Notice, SessionId, TTL, load_devices,
    push_message, save_devices,
};

fn subscription(endpoint: &str) -> PushSubscription {
    PushSubscription {
        endpoint: endpoint.to_owned(),
        p256dh: String::from(
            "BGa4N1PI79lboMR_YrwCiCsgp35DRvedt7opHcf0yM3iOBTSoQYqQLwWxAfRKE6tsDnReWmhsImkhDF_DBdkNSU",
        ),
        auth: String::from("EvcWjEgzr4rbvhfi3yds0A"),
    }
}

#[test]
fn notice_carries_only_encrypted_routing_metadata() -> anyhow::Result<()> {
    let request = FreshRequest {
        seq: HostSeq(17),
        session: SessionId(42),
    };
    let host = "0a".repeat(32);
    let notice = Notice::from_request(&host, request, 10);
    let plain = serde_json::to_value(&notice)?;
    assert_eq!(
        plain,
        serde_json::json!({
            "host": host,
            "session": "0000000000000000000000001A",
            "event": 17,
            "expires": 310,
        }),
    );
    let key = VapidSignatureBuilder::from_base64_no_sub(
        "IQ9Ur0ykXoHS9gzfYX0aBjy9lvdrjx_PFUXmie9YRcY",
    )?;
    let device = subscription("https://web.push.apple.com/fixture");
    let message = push_message(
        &key,
        &SubscriptionInfo::new(device.endpoint, device.p256dh, device.auth),
        &notice,
    )?;
    let payload = message
        .payload
        .ok_or_else(|| anyhow::anyhow!("missing encrypted payload"))?;
    assert_eq!(message.ttl, TTL);
    assert_eq!(payload.content_encoding, ContentEncoding::Aes128Gcm);
    assert!(payload.content.len() > serde_json::to_vec(&notice)?.len());
    Ok(())
}

#[tokio::test]
async fn replay_is_for_clients_and_only_new_requests_reach_push()
-> anyhow::Result<()> {
    let log = Log::spawn(String::from("push test"), host::log::Epoch(1));
    let session = SessionId(42);
    let question = |request| EventKind::QuestionAsked {
        request: RequestId(request),
        questions: Vec::new(),
    };
    log.append(session, question(1)).await?;
    let mut live = log.follow_requests().await?;
    let replay = log.subscribe(HostSeq::BEFORE_FIRST).await?.replay;
    assert_eq!(replay.len(), 1);
    assert!(matches!(
        live.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    log.append(session, EventKind::SessionReady).await?;
    assert!(matches!(
        live.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    log.append(session, question(2)).await?;
    let opened = live.try_recv()?;
    assert_eq!(
        opened,
        FreshRequest {
            session,
            seq: HostSeq(3)
        }
    );
    Ok(())
}

#[test]
fn only_browser_push_service_endpoints_pass_validation() {
    assert!(host::push::valid(&subscription(
        "https://web.push.apple.com/fixture"
    )));
    assert!(host::push::valid(&subscription(
        "https://fcm.googleapis.com/fcm/send/fixture"
    )));
    assert!(!host::push::valid(&subscription(
        "https://www.example.com/fixture"
    )));
    assert!(!host::push::valid(&subscription(
        "https://fcm.googleapis.com/unrelated/fixture"
    )));
}

#[test]
fn subscriptions_are_replaced_as_one_private_snapshot() -> anyhow::Result<()> {
    let binary = std::env::current_exe()?;
    let root = binary.ancestors().nth(3).ok_or_else(|| {
        anyhow::anyhow!("the test binary is not in target/debug/deps")
    })?;
    let nonce = getrandom::u64()?;
    let dir = root
        .join("tmp")
        .join(format!("conductor-push-{nonce:016x}"));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("push-subscriptions");
    let device = subscription("https://web.push.apple.com/fixture");
    let saved = Devices::from([(device.endpoint.clone(), device)]);
    save_devices(&path, &postcard::to_stdvec(&saved)?)?;
    assert_eq!(load_devices(&path)?, saved);
    save_devices(&path, &postcard::to_stdvec(&Devices::new())?)?;
    assert!(load_devices(&path)?.is_empty());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path)?.permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
