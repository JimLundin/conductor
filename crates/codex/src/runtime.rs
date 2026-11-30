use agents::Step;
use agents::runtime::{
    Command, Event, Lifecycle, Outcome, Report, Start, Started,
};
use agents::{CloseReason, Effort};

use crate::hub::Routed;
use crate::mapping::codex_note;
use crate::prelude::*;
use crate::{
    ApprovalId, ApprovalPolicy, Decision, Sandbox, ThreadId, ThreadOptions,
    TurnId, codex_answer, codex_steps,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub options: ThreadOptions,
    pub resume: Option<ThreadId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    SendTurn {
        text: String,
        effort: Option<Effort>,
    },
    Interrupt(TurnId),
    Respond {
        thread: Option<ThreadId>,
        id: ApprovalId,
        decision: Decision,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    Sent,
    Interrupted,
    Replied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Command(Command),
    Opened(Result<ThreadId, String>),
    Called {
        then: Then,
        outcome: Result<(), String>,
    },
    Event(Option<Routed>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Open(Open),
    Call { call: Call, then: Then },
    Runtime(Report),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Runtime {
    lifecycle: Lifecycle,
}

impl From<Report> for Effect {
    fn from(report: Report) -> Self {
        Self::Runtime(report)
    }
}

impl Runtime {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            lifecycle: Lifecycle::new(),
        }
    }

    pub fn step(&mut self, input: Input) -> Vec<Effect> {
        match input {
            Input::Command(command) => self.command(command),
            Input::Opened(Ok(thread)) => self.lifecycle.started(Started {
                conversation: thread.0,
            }),
            Input::Opened(Err(error)) => {
                Report::emit(Outcome::Started(Err(error)))
            }
            Input::Called { then, outcome } => {
                Report::emit(answered(then, outcome))
            }
            Input::Event(Some(routed)) => self.routed(routed),
            Input::Event(None) => self.lifecycle.ended(),
        }
    }

    fn command(&mut self, command: Command) -> Vec<Effect> {
        if let Some(refused) = self.lifecycle.refusal(&command) {
            return refused;
        }
        match command {
            Command::Start(start) => Vec::from([Effect::Open(open(start))]),
            Command::Shutdown => Vec::from([
                self.lifecycle.release().into(),
                Report::Emit(Event::Outcome(Outcome::ShutDown(Ok(())))).into(),
            ]),
            Command::Send { text, effort } => {
                call(Call::SendTurn { text, effort }, Then::Sent)
            }
            Command::Interrupt(turn) => {
                call(Call::Interrupt(TurnId(turn.0)), Then::Interrupted)
            }
            Command::Reply { native, reply, .. } => {
                let (thread, id) = crate::children::request(native);
                call(
                    Call::Respond {
                        thread,
                        id,
                        decision: codex_answer(reply),
                    },
                    Then::Replied,
                )
            }
        }
    }

    fn routed(&mut self, routed: Routed) -> Vec<Effect> {
        match routed {
            Routed::Codex(event) => {
                let note = codex_note(&event);
                self.lifecycle.steps(codex_steps(event), note)
            }
            Routed::Subagent(steps) => self.lifecycle.steps(steps, None),
            Routed::Stopped { reason } => self.lifecycle.steps(
                Vec::from([Step::Closed(CloseReason::Stopped { reason })]),
                None,
            ),
        }
    }
}

fn open(start: Start) -> Open {
    Open {
        resume: start.conversation.map(ThreadId),
        options: ThreadOptions {
            cwd: start.directory.0,
            model: start.model.map(|model| model.0),
            effort: start.effort,
            approval_policy: ApprovalPolicy::OnRequest,
            sandbox: Sandbox::WorkspaceWrite,
            instructions: start.instructions,
        },
    }
}

const fn answered(then: Then, outcome: Result<(), String>) -> Outcome {
    match then {
        Then::Sent => Outcome::Sent(outcome),
        Then::Interrupted => Outcome::Interrupted(outcome),
        Then::Replied => Outcome::Replied(outcome),
    }
}

fn call(call: Call, then: Then) -> Vec<Effect> {
    Vec::from([Effect::Call { call, then }])
}

#[cfg(test)]
mod tests;
