use agents::runtime::{
    Command, Directory, Event, Outcome, Report, Session, Start, Started,
};
use agents::{ClientName, Decision, Effort, ModelId};
use agents::{NativeRequest, NativeTurn, Reply};

use super::{Call, Effect, Input, Refusal, Runtime, Spawn, Then};
use crate::{PermissionDecision, PermissionRequestId, Resume, SessionId};

fn id(text: &str) -> SessionId {
    SessionId(String::from(text))
}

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

fn start(conversation: Option<&str>) -> Input {
    Input::Command(Command::Start(Start {
        instructions: None,
        session: Session(1),
        directory: Directory(text("/work")),
        model: Some(ModelId(text("haiku"))),
        effort: Some(Effort::Low),
        conversation: conversation.map(text),
    }))
}

fn spawn(resume: Resume) -> Effect {
    Effect::Spawn(Spawn {
        instructions: None,
        session: Session(1),
        directory: Directory(text("/work")),
        model: Some(text("haiku")),
        effort: Some(Effort::Low),
        resume,
    })
}

fn missing(session: &str) -> Input {
    Input::Spawned(Err(Refusal {
        message: text("missing"),
        missing: Some(id(session)),
    }))
}

fn started(conversation: &str) -> Vec<Effect> {
    outcome(Outcome::Started(Ok(Started {
        conversation: text(conversation),
    })))
}

fn running() -> Runtime {
    let mut runtime = Runtime::new();
    let _ = walk(
        &mut runtime,
        Vec::from([start(Some("saved")), Input::Spawned(Ok(id("saved")))]),
    );
    runtime
}

#[test]
fn a_missing_saved_conversation_starts_fresh() {
    let mut runtime = Runtime::new();
    let seen = walk(
        &mut runtime,
        Vec::from([
            start(Some("conv")),
            missing("conv"),
            Input::Spawned(Ok(id("new"))),
        ]),
    );
    assert_eq!(
        seen,
        [
            Vec::from([spawn(Resume::Session(id("conv")))]),
            Vec::from([spawn(Resume::Fresh)]),
            started("new"),
        ]
    );
}

#[test]
fn a_turn_at_another_effort_changes_it_in_the_process_first() {
    let mut runtime = running();
    let seen = walk(
        &mut runtime,
        Vec::from([
            Input::Command(Command::Send {
                text: text("hi"),
                effort: Some(Effort::High),
            }),
            Input::Called {
                then: Then::Retuned(text("hi")),
                outcome: Ok(()),
            },
            Input::Called {
                then: Then::Sent,
                outcome: Ok(()),
            },
            Input::Command(Command::Send {
                text: text("again"),
                effort: Some(Effort::Low),
            }),
            Input::Called {
                then: Then::Retuned(text("again")),
                outcome: Err(text("busy")),
            },
        ]),
    );
    assert_eq!(
        seen,
        [
            Vec::from([Effect::Call {
                call: Call::SetEffort(Effort::High),
                then: Then::Retuned(text("hi")),
            }]),
            Vec::from([Effect::Call {
                call: Call::SendUser(text("hi")),
                then: Then::Sent,
            }]),
            outcome(Outcome::Sent(Ok(()))),
            Vec::from([Effect::Call {
                call: Call::SetEffort(Effort::Low),
                then: Then::Retuned(text("again")),
            }]),
            outcome(Outcome::Sent(Err(text("busy")))),
        ]
    );
}

#[test]
fn commands_become_calls_on_the_running_cli() {
    let mut runtime = running();
    assert_eq!(
        walk(
            &mut runtime,
            Vec::from([
                Input::Command(Command::Interrupt(NativeTurn(text("saved")))),
                Input::Command(Command::Reply {
                    native: NativeRequest(text("perm-1")),
                    reply: Reply::Decide(Decision::Approve),
                    by: ClientName(text("phone")),
                }),
                Input::Command(Command::Shutdown),
            ]),
        ),
        [
            Vec::from([Effect::Call {
                call: Call::Interrupt,
                then: Then::Interrupted,
            }]),
            Vec::from([Effect::Call {
                call: Call::Respond {
                    id: PermissionRequestId(text("perm-1")),
                    decision: PermissionDecision::Allow,
                },
                then: Then::Replied,
            }]),
            Vec::from([Effect::Shutdown]),
        ],
    );
}
