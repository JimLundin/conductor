use super::{Command, Event, Outcome, Started};
use crate::prelude::*;
use crate::{CloseReason, Note, Step};

pub const NOT_RUNNING: &str = "the agent is not running";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    Release,
    Emit(Event),
    Log(Note),
}

impl Report {
    #[must_use]
    pub fn emit<E: From<Self>>(outcome: Outcome) -> Vec<E> {
        Vec::from([Self::Emit(Event::Outcome(outcome)).into()])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lifecycle {
    running: bool,
}

impl Lifecycle {
    #[must_use]
    pub const fn new() -> Self {
        Self { running: false }
    }

    #[must_use]
    pub const fn running(&self) -> bool {
        self.running
    }

    #[must_use]
    pub fn refusal<E: From<Report>>(
        &self,
        command: &Command,
    ) -> Option<Vec<E>> {
        if self.running {
            return None;
        }
        match command {
            Command::Send { .. }
            | Command::Interrupt(_)
            | Command::Reply { .. } => {
                Some(Report::emit(command.failed(NOT_RUNNING)))
            }
            Command::Start(_) | Command::Shutdown => None,
        }
    }

    pub fn started<E: From<Report>>(&mut self, started: Started) -> Vec<E> {
        self.running = true;
        Report::emit(Outcome::Started(Ok(started)))
    }

    pub fn shut_down<E: From<Report>>(
        &mut self,
        outcome: Result<(), String>,
    ) -> Vec<E> {
        self.running = false;
        Report::emit(Outcome::ShutDown(outcome))
    }

    pub const fn release(&mut self) -> Report {
        self.running = false;
        Report::Release
    }

    pub fn ended<E: From<Report>>(&mut self) -> Vec<E> {
        if self.running {
            self.steps(
                Vec::from([Step::Closed(CloseReason::Exited {
                    status: String::from("the agent's events ended"),
                })]),
                None,
            )
        } else {
            Vec::new()
        }
    }

    pub fn steps<E: From<Report>>(
        &mut self,
        steps: Vec<Step>,
        note: Option<Note>,
    ) -> Vec<E> {
        let mut reports: Vec<E> = note
            .into_iter()
            .map(|entry| Report::Log(entry).into())
            .collect();
        for step in steps {
            let closed = matches!(step, Step::Closed(_));
            reports.push(Report::Emit(Event::Step(step)).into());
            if closed {
                reports.push(self.release().into());
            }
        }
        reports
    }
}

#[cfg(test)]
mod tests;
