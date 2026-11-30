use agents::ToolCallId;
use host::log::{Event, FORMAT, HostSeq};
use host::session::{EventKind, RequestId, SessionId};
use link::CommandResult;

use super::trace::Trace;
use super::{Storage, conversation, event, store_receipt};

#[test]
fn every_stored_variant_keeps_its_place_in_this_format() {
    let trace = Trace::default()
        .with_text("an issue id of 8 base 32 digits", "00000000")
        .with_text("a project id of 6 base 32 digits", "000000")
        .with_text("lowercase words joined by `-`", "a")
        .of::<Event>()
        .of::<CommandResult>();
    assert!(trace.complete());
    assert_eq!(
        format!("format {FORMAT}\n{}", trace.render()),
        include_str!("stored-variants.txt"),
        "a stored variant moved or was added: bump host::log::FORMAT and write the new order to storage/stored-variants.txt"
    );
}

#[test]
fn committed_events_receipts_and_conversations_reopen_together()
-> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir()
        .join(format!("conductor-durable-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let first = Storage::open(&path)?;
    let epoch = first.epoch()?;
    let opened = Event {
        seq: HostSeq(1),
        session: SessionId(7),
        kind: EventKind::RequestOpened {
            request: RequestId(1),
            call: ToolCallId(String::from("tool")),
            tool: agents::ToolKind::Other {
                name: String::from("test"),
                detail: String::new(),
            },
            reason: None,
            for_session: None,
        },
    };
    let write = first.begin()?;
    event(&write, &opened)?;
    conversation(&write, SessionId(7), "native-conversation")?;
    store_receipt(
        &write,
        link::CommandId(uuid::Uuid::from_u128(1)),
        &CommandResult::Session(host::session::SessionResult::Accepted),
    )?;
    write.commit()?;
    drop(first);
    let second = Storage::open(&path)?;
    assert_eq!(second.epoch()?, epoch);
    assert_eq!(second.events()?, std::slice::from_ref(&opened));
    assert_eq!(
        second.conversation(SessionId(7))?,
        Some(String::from("native-conversation"))
    );
    assert_eq!(
        second.receipt(link::CommandId(uuid::Uuid::from_u128(1)))?,
        Some(CommandResult::Session(
            host::session::SessionResult::Accepted
        ))
    );
    drop(second);
    let _ = std::fs::remove_file(path);
    Ok(())
}

#[test]
fn an_uncommitted_command_leaves_neither_effects_nor_receipt()
-> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir()
        .join(format!("conductor-rollback-{}.redb", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let first = Storage::open(&path)?;
    let write = first.begin()?;
    event(
        &write,
        &Event {
            seq: HostSeq(1),
            session: SessionId(1),
            kind: EventKind::SessionReady,
        },
    )?;
    store_receipt(
        &write,
        link::CommandId(uuid::Uuid::from_u128(1)),
        &CommandResult::Session(host::session::SessionResult::Accepted),
    )?;
    drop(write);
    drop(first);
    let second = Storage::open(&path)?;
    assert_eq!(second.events()?, Vec::new());
    assert_eq!(
        second.receipt(link::CommandId(uuid::Uuid::from_u128(1)))?,
        None
    );
    drop(second);
    let _ = std::fs::remove_file(path);
    Ok(())
}
