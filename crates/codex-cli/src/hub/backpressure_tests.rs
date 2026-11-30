use std::time::Duration;

use install::Home;
use tokio::sync::oneshot;

use crate::replay_support::{TestResult, committed_fake_cli_path};

use super::{CodexServer, Command, Input, ServerOptions, Task, Up};

#[tokio::test]
async fn credential_rotation_stops_a_server_with_a_full_event_queue()
-> TestResult<()> {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR"))?;
    let cwd = dir.path().to_path_buf();
    let mut frames = String::from(
        "{\"id\":1,\"result\":{\"userAgent\":\"codex-test/1.0.0\"}}\n",
    );
    frames.push_str(&"{\"method\":\"conductor/testUnknown\"}\n".repeat(4097));
    std::fs::write(cwd.join("stdout.jsonl"), frames)?;
    let options = ServerOptions {
        codex_path: committed_fake_cli_path(),
        home: Home::User,
        credential: None,
        cwd,
    };
    let (server, events) = CodexServer::open(options.clone()).await?;
    let mut task = Task::new(options);
    task.server = Some(Up { server, events });
    let _ = task
        .machine
        .step::<(), ()>(codex::hub::Input::Spawned(Ok(())));
    let (reply, answer) = oneshot::channel();
    tokio::time::timeout(Duration::from_secs(20), async {
        let events = &task.server.as_ref().ok_or("server missing")?.events;
        while events.capacity() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        task.apply_input_depth_first(Input::Command(Command::Credential {
            credential: Some(codex::CodexCredential::Provider {
                name: String::from("Test gateway"),
                base_url: String::from("https://gateway.example"),
                model: String::from("test-model"),
                key: String::from("conductor-test-key"),
            }),
            reply,
        }))
        .await
        .map_err(|_| "hub stopped")?;
        answer.await??;
        assert!(task.server.is_none());
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await??;
    Ok(())
}
