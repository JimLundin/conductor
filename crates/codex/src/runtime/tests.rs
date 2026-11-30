use agents::runtime::{
    Command, Directory, Event, Outcome, Report, Session, Start, Started,
};
use agents::{ClientName, CloseReason, Decision as Chosen, Effort, ModelId};
use agents::{NativeRequest, NativeTurn, Note, Reply, Step};
use serde_json::json;

use super::{Call, Effect, Input, Open, Runtime, Then};
use crate::hub::Routed;
use crate::{
    ApprovalId, ApprovalPolicy, CodexEvent, Decision, Sandbox, ThreadEvent,
    ThreadId, ThreadOptions, TurnId,
};

fn text(value: &str) -> String {
    String::from(value)
}

fn walk(runtime: &mut Runtime, inputs: Vec<Input>) -> Vec<Vec<Effect>> {
    inputs
        .into_iter()
        .map(|input| runtime.step(input))
        .collect()
}

fn outcome(outcome: Outcome) -> Vec<Effect> {
    Vec::from([Report::Emit(Event::Outcome(outcome)).into()])
}

fn running() -> Runtime {
    let mut runtime = Runtime::new();
    let _ = runtime.step(Input::Opened(Ok(ThreadId(text("th_1")))));
    runtime
}

#[test]
fn a_start_resumes_the_saved_conversation_with_the_preset() {
    let mut runtime = Runtime::new();
    let seen = walk(
        &mut runtime,
        Vec::from([
            Input::Command(Command::Start(Start {
                instructions: None,
                session: Session(1),
                directory: Directory(text("/work")),
                model: Some(ModelId(text("gpt"))),
                effort: Some(Effort::High),
                conversation: Some(text("th_1")),
            })),
            Input::Opened(Ok(ThreadId(text("th_1")))),
        ]),
    );
    assert_eq!(
        seen,
        [
            Vec::from([Effect::Open(Open {
                options: ThreadOptions {
                    instructions: None,
                    cwd: text("/work"),
                    model: Some(text("gpt")),
                    effort: Some(Effort::High),
                    approval_policy: ApprovalPolicy::OnRequest,
                    sandbox: Sandbox::WorkspaceWrite,
                },
                resume: Some(ThreadId(text("th_1"))),
            })]),
            outcome(Outcome::Started(Ok(Started {
                conversation: text("th_1"),
            }))),
        ]
    );
}

#[test]
fn commands_become_requests_on_the_running_thread() {
    let mut runtime = running();
    let seen = walk(
        &mut runtime,
        Vec::from([
            Input::Command(Command::Send {
                text: text("hi"),
                effort: Some(Effort::Low),
            }),
            Input::Called {
                then: Then::Sent,
                outcome: Ok(()),
            },
            Input::Command(Command::Interrupt(NativeTurn(text("tu_1")))),
            Input::Command(Command::Reply {
                native: NativeRequest(text("integer:7")),
                reply: Reply::Decide(Chosen::Deny),
                by: ClientName(text("phone")),
            }),
        ]),
    );
    assert_eq!(
        seen,
        [
            Vec::from([Effect::Call {
                call: Call::SendTurn {
                    text: text("hi"),
                    effort: Some(Effort::Low),
                },
                then: Then::Sent,
            }]),
            outcome(Outcome::Sent(Ok(()))),
            Vec::from([Effect::Call {
                call: Call::Interrupt(TurnId(text("tu_1"))),
                then: Then::Interrupted,
            }]),
            Vec::from([Effect::Call {
                call: Call::Respond {
                    thread: None,
                    id: ApprovalId(text("integer:7")),
                    decision: Decision::Decline,
                },
                then: Then::Replied,
            }]),
        ]
    );
}

#[test]
fn shutdown_releases_the_thread_without_stopping_the_server() {
    assert_eq!(
        running().step(Input::Command(Command::Shutdown)),
        [
            Report::Release.into(),
            Report::Emit(Event::Outcome(Outcome::ShutDown(Ok(())))).into(),
        ],
    );
}

#[test]
fn stopping_releases_the_thread_and_reports_why() {
    assert_eq!(
        running().step(Input::Event(Some(Routed::Stopped {
            reason: text("new Codex credential"),
        }))),
        [
            Report::Emit(Event::Step(Step::Closed(CloseReason::Stopped {
                reason: text("new Codex credential"),
            })))
            .into(),
            Report::Release.into(),
        ],
    );
}

#[test]
fn unknown_thread_frame_diagnostics_only_keep_the_thread_id() {
    assert_eq!(
        running().step(Input::Event(Some(Routed::Codex(
            CodexEvent::Thread {
                thread: ThreadId(text("th_1")),
                event: ThreadEvent::Unknown(json!({ "method": "private-test-marker", "content": "private-test-marker" })),
            }
        )))),
        [Report::Log(Note::UnmappedOnThread {
            provider: crate::PROVIDER,
            thread: text("th_1"),
            frame: text("unknown"),
        })
        .into()],
    );
}
