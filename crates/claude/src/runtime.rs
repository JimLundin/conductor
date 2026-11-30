use agents::Effort;
use agents::Note;
use agents::runtime::{
    Command, Directory, Lifecycle, Outcome, Report, Session, Start, Started,
};

use crate::prelude::*;
use crate::{
    ClaudeEvent, PermissionDecision, PermissionRequestId, Resume, SessionId,
    claude_answer, claude_steps,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub message: String,
    pub missing: Option<SessionId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spawn {
    pub session: Session,
    pub directory: Directory,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub resume: Resume,
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    SetEffort(Effort),
    SendUser(String),
    Interrupt,
    Respond {
        id: PermissionRequestId,
        decision: PermissionDecision,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Then {
    Retuned(String),
    Sent,
    Interrupted,
    Replied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Command(Command),
    Spawned(Result<SessionId, Refusal>),
    Called {
        then: Then,
        outcome: Result<(), String>,
    },
    ShutDown(Result<(), String>),
    Event(Option<ClaudeEvent>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Spawn(Spawn),
    Call { call: Call, then: Then },
    Shutdown,
    Runtime(Report),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Runtime {
    lifecycle: Lifecycle,
    starting: Option<Spawn>,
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
            starting: None,
        }
    }

    pub fn step(&mut self, input: Input) -> Vec<Effect> {
        match input {
            Input::Command(command) => self.command(command),
            Input::Spawned(spawned) => self.spawned(spawned),
            Input::Called { then, outcome } => called(then, outcome),
            Input::ShutDown(outcome) => self.lifecycle.shut_down(outcome),
            Input::Event(Some(event)) => self.event(event),
            Input::Event(None) => self.lifecycle.ended(),
        }
    }

    fn command(&mut self, command: Command) -> Vec<Effect> {
        if let Some(refused) = self.lifecycle.refusal(&command) {
            return refused;
        }
        match command {
            Command::Start(start) => self.start(start),
            Command::Shutdown if self.lifecycle.running() => {
                Vec::from([Effect::Shutdown])
            }
            Command::Shutdown => Report::emit(Outcome::ShutDown(Ok(()))),
            Command::Send { text, effort } => Vec::from([send(text, effort)]),
            Command::Interrupt(_) => Vec::from([Effect::Call {
                call: Call::Interrupt,
                then: Then::Interrupted,
            }]),
            Command::Reply { native, reply, by } => Vec::from([Effect::Call {
                call: Call::Respond {
                    id: PermissionRequestId(native.0),
                    decision: claude_answer(reply, &by),
                },
                then: Then::Replied,
            }]),
        }
    }

    fn start(&mut self, start: Start) -> Vec<Effect> {
        let Start {
            session,
            directory,
            model,
            effort,
            conversation,
            instructions,
        } = start;
        let resume = conversation
            .map(SessionId)
            .map_or(Resume::Fresh, Resume::Session);
        let spawn = Spawn {
            session,
            directory,
            model: model.map(|chosen| chosen.0),
            effort,
            resume,
            instructions,
        };
        self.starting = Some(spawn.clone());
        Vec::from([Effect::Spawn(spawn)])
    }

    fn spawned(&mut self, spawned: Result<SessionId, Refusal>) -> Vec<Effect> {
        let starting = self.starting.take();
        match (spawned, starting) {
            (Ok(id), _) => {
                self.lifecycle.started(Started { conversation: id.0 })
            }
            (Err(refusal), Some(spawn))
                if refusal.missing.is_some()
                    && matches!(spawn.resume, Resume::Session(_)) =>
            {
                let next = Spawn {
                    resume: Resume::Fresh,
                    ..spawn
                };
                self.starting = Some(next.clone());
                Vec::from([Effect::Spawn(next)])
            }
            (Err(refusal), _) => {
                Report::emit(Outcome::Started(Err(refusal.message)))
            }
        }
    }

    fn event(&mut self, event: ClaudeEvent) -> Vec<Effect> {
        let note = match &event {
            ClaudeEvent::Unknown(_) => Some(Note::unmapped(
                crate::PROVIDER,
                String::from("unknown"),
                None,
            )),
            _ => None,
        };
        self.lifecycle.steps(claude_steps(event), note)
    }
}

const fn send(text: String, effort: Option<Effort>) -> Effect {
    match effort {
        Some(changed) => Effect::Call {
            call: Call::SetEffort(changed),
            then: Then::Retuned(text),
        },
        None => Effect::Call {
            call: Call::SendUser(text),
            then: Then::Sent,
        },
    }
}

fn called(then: Then, outcome: Result<(), String>) -> Vec<Effect> {
    match (then, outcome) {
        (Then::Retuned(text), Ok(())) => Vec::from([send(text, None)]),
        (Then::Retuned(_), Err(error)) => {
            Report::emit(Outcome::Sent(Err(error)))
        }
        (Then::Sent, sent) => Report::emit(Outcome::Sent(sent)),
        (Then::Interrupted, interrupted) => {
            Report::emit(Outcome::Interrupted(interrupted))
        }
        (Then::Replied, replied) => Report::emit(Outcome::Replied(replied)),
    }
}

#[cfg(test)]
mod tests;
