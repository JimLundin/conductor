use host::session::{SessionId, SessionRefusal, SessionResult};

use super::CommandResult;

#[test]
fn stored_receipts_use_the_current_format()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        postcard::from_bytes::<CommandResult>(&[0, 0])?,
        CommandResult::Session(SessionResult::Accepted)
    );
    assert_eq!(
        postcard::from_bytes::<CommandResult>(&[0, 2, 3])?,
        CommandResult::Session(SessionResult::Refused(
            SessionRefusal::SessionClosed
        ))
    );
    Ok(())
}

#[test]
fn a_session_id_is_written_on_the_link_as_in_its_branch_and_logs()
-> Result<(), Box<dyn std::error::Error>> {
    let id = SessionId(u128::MAX);
    assert_eq!(id.to_string(), "7ZZZZZZZZZZZZZZZZZZZZZZZZZ");
    assert_eq!(serde_json::to_string(&id)?, format!("\"{id}\""));
    Ok(())
}
