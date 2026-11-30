use std::time::Duration;

use agents::Output;
use host::log::HostSeq;
use host::session::{EventKind, SessionId};
use link::CommandId;

use super::{
    BeginCommand, CommandLease, CommandResult, CommandStart, Kind, Log, LogMsg,
    TransportStopped,
};
use tokio::sync::oneshot;

async fn lease(log: &Log, key: u128) -> Result<CommandLease, crate::Stopped> {
    match log
        .begin(CommandId(uuid::Uuid::from_u128(key)), Kind::Session)
        .await?
    {
        BeginCommand::Execute(lease) => Ok(lease),
        BeginCommand::Cached(_) => Err(crate::Stopped {}),
    }
}

#[tokio::test]
async fn receipts_wait_for_commit_without_holding_the_event_transaction()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!("receipts-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let log = Log::open(String::from("test"), &path)?;
    let receipt = match log
        .begin(CommandId(uuid::Uuid::from_u128(23)), Kind::Receipt)
        .await?
    {
        BeginCommand::Execute(lease) => Some(lease),
        BeginCommand::Cached(_) => None,
    }
    .ok_or("expected a value")?;
    let ordinary =
        tokio::time::timeout(Duration::from_secs(2), lease(&log, 24)).await??;
    let (finished_reply, mut finished) = oneshot::channel();
    log.inbox
        .send(LogMsg::Finish {
            key: CommandId(uuid::Uuid::from_u128(23)),
            completion: CommandResult::Session(
                host::session::SessionResult::Accepted,
            )
            .into(),
            reply: finished_reply,
        })
        .await?;
    let (retry_reply, retry) = oneshot::channel();
    log.inbox
        .send(LogMsg::Begin(CommandStart {
            key: CommandId(uuid::Uuid::from_u128(23)),
            kind: link::log::Kind::Session,
            reply: retry_reply,
        }))
        .await?;
    let _ = log.history().await?;
    assert_eq!(
        tokio::time::timeout(Duration::from_millis(20), &mut finished)
            .await
            .err()
            .map(|_| "pending"),
        Some("pending")
    );
    ordinary
        .finish(CommandResult::Session(
            host::session::SessionResult::Accepted,
        ))
        .await?;
    finished.await?;
    drop(receipt);
    let retried = match retry.await? {
        BeginCommand::Cached(result) => Some(result),
        BeginCommand::Execute(_) => None,
    };
    assert_eq!(
        retried,
        Some(CommandResult::Session(
            host::session::SessionResult::Accepted
        ))
    );
    log.shutdown(TransportStopped(())).await?;
    let reopened = Log::open(String::from("test"), &path)?;
    let cached = match reopened
        .begin(CommandId(uuid::Uuid::from_u128(23)), Kind::Receipt)
        .await?
    {
        BeginCommand::Cached(result) => Some(result),
        BeginCommand::Execute(_) => None,
    };
    assert_eq!(
        cached,
        Some(CommandResult::Session(
            host::session::SessionResult::Accepted
        ))
    );
    reopened.shutdown(TransportStopped(())).await?;
    Ok(())
}

#[tokio::test]
async fn shutdown_releases_storage_with_an_open_transaction()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!("shutdown-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let log = Log::open(String::from("test"), &path)?;
    let running = lease(&log, 1).await?;
    log.append(SessionId(1), EventKind::SessionReady).await?;
    log.shutdown(TransportStopped(())).await?;
    let reopened = Log::open(String::from("test"), &path)?;
    assert_eq!(reopened.history().await?, Vec::new());
    drop(running);
    reopened.shutdown(TransportStopped(())).await?;
    std::fs::remove_file(path)?;
    Ok(())
}

#[tokio::test]
async fn queued_cached_receipts_drain_in_order()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp");
    std::fs::create_dir_all(&directory)?;
    let path =
        directory.join(format!("receipt-queue-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let storage = super::Storage::open(&path)?;
    let transaction = storage.begin()?;
    for id in 1..=64 {
        super::storage::store_receipt(
            &transaction,
            CommandId(uuid::Uuid::from_u128(id)),
            &CommandResult::Session(host::session::SessionResult::Accepted),
        )?;
    }
    transaction.commit()?;
    drop(storage);
    let log = Log::open(String::from("test"), &path)?;
    let running = lease(&log, 0).await?;
    let mut queued = Vec::new();
    for id in 1..=64 {
        let (reply, answer) = oneshot::channel();
        log.inbox
            .send(LogMsg::Begin(CommandStart {
                key: CommandId(uuid::Uuid::from_u128(id)),
                kind: link::log::Kind::Session,
                reply,
            }))
            .await?;
        queued.push(answer);
    }
    let (reply, cache_miss) = oneshot::channel();
    log.inbox
        .send(LogMsg::Begin(CommandStart {
            key: CommandId(uuid::Uuid::from_u128(65)),
            kind: link::log::Kind::Session,
            reply,
        }))
        .await?;
    running
        .finish(CommandResult::Session(
            host::session::SessionResult::Accepted,
        ))
        .await?;
    let BeginCommand::Execute(last) = cache_miss.await? else {
        return Err("expected the cache miss to execute".into());
    };
    for mut answer in queued {
        assert!(matches!(
            answer.try_recv()?,
            BeginCommand::Cached(CommandResult::Session(
                host::session::SessionResult::Accepted
            ))
        ));
    }
    last.finish(CommandResult::Session(
        host::session::SessionResult::Accepted,
    ))
    .await?;
    log.shutdown(TransportStopped(())).await?;
    std::fs::remove_file(path)?;
    Ok(())
}

#[tokio::test]
async fn receipt_lease_drop_fails_closed()
-> Result<(), Box<dyn std::error::Error>> {
    let log = Log::spawn(String::from("test"), host::log::Epoch(1));
    let receipt = match log
        .begin(CommandId(uuid::Uuid::from_u128(23)), Kind::Receipt)
        .await?
    {
        BeginCommand::Execute(lease) => Some(lease),
        BeginCommand::Cached(_) => None,
    }
    .ok_or("expected a value")?;
    drop(receipt);
    tokio::time::timeout(Duration::from_secs(2), log.stopped()).await?;
    Ok(())
}

#[tokio::test]
async fn receipt_and_events_commit_before_live_and_queued_retries_drain()
-> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir()
        .join(format!("conductor-staging-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let log = Log::open(String::from("test"), &path)?;
    let first = lease(&log, 1).await?;
    let super::Subscription { mut live, .. } =
        log.subscribe(HostSeq::BEFORE_FIRST).await?;
    log.append(SessionId(1), EventKind::SessionReady).await?;
    log.append(
        SessionId(1),
        EventKind::Agent(Output::AssistantDelta {
            text: String::from("a"),
        }),
    )
    .await?;
    assert_eq!(
        log.subscribe(HostSeq::BEFORE_FIRST).await?.replay,
        Vec::new()
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_millis(20), live.recv())
            .await
            .err()
            .map(|_| String::from("staged")),
        Some(String::from("staged"))
    );
    let (duplicate_reply, duplicate) = oneshot::channel();
    log.inbox
        .send(LogMsg::Begin(CommandStart {
            key: CommandId(uuid::Uuid::from_u128(1)),
            kind: link::log::Kind::Session,
            reply: duplicate_reply,
        }))
        .await?;
    let (next_reply, next) = oneshot::channel();
    log.inbox
        .send(LogMsg::Begin(CommandStart {
            key: CommandId(uuid::Uuid::from_u128(2)),
            kind: link::log::Kind::Session,
            reply: next_reply,
        }))
        .await?;
    first
        .finish(CommandResult::Session(
            host::session::SessionResult::Accepted,
        ))
        .await?;
    assert_eq!(live.recv().await?.kind, EventKind::SessionReady);
    assert_eq!(live.recv().await?.seq, HostSeq(1));
    let cached = match duplicate.await? {
        BeginCommand::Cached(result) => Some(result),
        BeginCommand::Execute(_) => None,
    };
    assert_eq!(
        cached,
        Some(CommandResult::Session(
            host::session::SessionResult::Accepted
        ))
    );
    let second = match next.await? {
        BeginCommand::Execute(lease) => Some(lease),
        BeginCommand::Cached(_) => None,
    }
    .ok_or("expected a value")?;
    second
        .finish(CommandResult::Session(
            host::session::SessionResult::Accepted,
        ))
        .await?;
    log.shutdown(TransportStopped(())).await?;
    let reopened = Log::open(String::from("test"), &path)?;
    assert_eq!(
        reopened
            .subscribe(HostSeq::BEFORE_FIRST)
            .await?
            .replay
            .len(),
        1
    );
    let cached = match reopened
        .begin(CommandId(uuid::Uuid::from_u128(1)), Kind::Session)
        .await?
    {
        BeginCommand::Cached(result) => Some(result),
        BeginCommand::Execute(_) => None,
    };
    assert_eq!(
        cached,
        Some(CommandResult::Session(
            host::session::SessionResult::Accepted
        ))
    );
    reopened.shutdown(TransportStopped(())).await?;
    let _ = std::fs::remove_file(path);
    Ok(())
}

#[tokio::test]
async fn cancelled_capture_preserves_the_turn_start_but_rolls_back_its_suffix()
-> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!(
        "conductor-capture-barrier-{}.redb",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let log = Log::open(String::from("test"), &path)?;
    let command = lease(&log, 9).await?;
    let started = EventKind::NativeTurnStarted {
        turn_start: Some(HostSeq(4)),
    };
    log.append(SessionId(1), started.clone()).await?;
    log.barrier().await?;
    assert_eq!(
        log.subscribe(HostSeq::BEFORE_FIRST)
            .await?
            .replay
            .into_iter()
            .map(|event| event.kind)
            .collect::<Vec<EventKind>>(),
        Vec::from([started.clone()])
    );
    log.append(
        SessionId(1),
        EventKind::SnapshotRecorded {
            snapshot: host::workspace::Snapshot {
                turn_start: Some(HostSeq(4)),
                commit: String::from("captured"),
            },
        },
    )
    .await?;
    let inbox = log.inbox.clone();
    drop(command);
    tokio::time::timeout(Duration::from_secs(2), inbox.closed()).await?;
    let reopened = Log::open(String::from("test"), &path)?;
    assert_eq!(
        reopened
            .history()
            .await?
            .into_iter()
            .map(|event| event.kind)
            .collect::<Vec<EventKind>>(),
        Vec::from([started])
    );
    let retried = lease(&reopened, 9).await?;
    retried
        .finish(CommandResult::Session(
            host::session::SessionResult::Accepted,
        ))
        .await?;
    reopened.shutdown(TransportStopped(())).await?;
    let _ = std::fs::remove_file(path);
    Ok(())
}

#[tokio::test]
async fn dropping_an_unfinished_command_rolls_back_and_fails_closed()
-> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir()
        .join(format!("conductor-abort-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let log = Log::open(String::from("test"), &path)?;
    let command = lease(&log, 1).await?;
    log.append(SessionId(1), EventKind::SessionReady).await?;
    let inbox = log.inbox.clone();
    drop(command);
    tokio::time::timeout(Duration::from_secs(2), inbox.closed()).await?;
    assert_eq!(
        log.history().await.err().map(|_| String::from("stopped")),
        Some(String::from("stopped"))
    );
    let reopened = Log::open(String::from("test"), &path)?;
    assert_eq!(reopened.history().await?, Vec::new());
    let retried = lease(&reopened, 1).await?;
    retried
        .finish(CommandResult::Session(
            host::session::SessionResult::Accepted,
        ))
        .await?;
    reopened.shutdown(TransportStopped(())).await?;
    let _ = std::fs::remove_file(path);
    Ok(())
}
