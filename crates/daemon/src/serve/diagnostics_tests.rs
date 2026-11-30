use std::path::Path;
use std::sync::Arc;

use agents::Answer;
use host::session::{RequestId, SessionCommand, SessionId};
use link::Command;
use link::CommandId;
use vcs::Kept;

#[test]
fn command_and_workspace_diagnostics_omit_payloads() -> anyhow::Result<()> {
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    std::fs::create_dir_all(&directory)?;
    let path = directory
        .join(format!("daemon-diagnostics-{}.log", std::process::id()));
    let output = std::fs::File::create(&path)?;
    tracing::subscriber::with_default(
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Arc::new(output))
            .finish(),
        || {
            super::trace_command(
                CommandId(uuid::Uuid::from_u128(1)),
                &Command::Session(SessionCommand::SendMessage {
                    session: SessionId(1),
                    text: String::from("synthetic-message-marker"),
                }),
            );
            super::trace_command(
                CommandId(uuid::Uuid::from_u128(2)),
                &Command::Session(SessionCommand::Answer {
                    session: SessionId(1),
                    request: RequestId(1),
                    answers: vec![Answer(vec![String::from(
                        "synthetic-answer-marker",
                    )])],
                }),
            );
            crate::workspace::trace_removed(
                "conductor/1",
                &Kept::Pushed {
                    remote: String::from(
                        "https://synthetic-credential-marker@example.invalid/repo",
                    ),
                },
            );
        },
    );
    let logged = std::fs::read_to_string(&path)?;
    std::fs::remove_file(path)?;
    assert!(logged.contains(
        r#"command=00000000-0000-0000-0000-000000000001 operation="send_message""#
    ));
    assert!(logged.contains(
        r#"command=00000000-0000-0000-0000-000000000002 operation="answer""#
    ));
    assert!(logged.contains("pushed"));
    assert!(!logged.contains("synthetic-"));
    Ok(())
}
