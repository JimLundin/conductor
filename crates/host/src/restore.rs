use alloc::collections::BTreeMap;
use alloc::format;

use crate::log::Event;
use crate::registry::InstanceId;
use crate::session::SessionDirectory;
use crate::session::{EventKind, RequestId, Resolution, SessionId};
use agents::{CloseReason, TurnOutcome};

use crate::prelude::*;
use crate::session::Choice;
use crate::snapshots::Book;
pub use crate::snapshots::SnapshotPlan;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub session: SessionId,
    pub instance: InstanceId,
    pub directory: SessionDirectory,
    pub choice: Choice,
}

pub fn histories(
    history: Vec<Event>,
) -> impl Iterator<Item = (Created, Vec<Event>)> {
    let mut created = Vec::new();
    let mut sessions = BTreeMap::<SessionId, Vec<Event>>::new();
    for event in history {
        if let EventKind::SessionCreated {
            instance,
            directory,
            model,
            effort,
            ..
        } = &event.kind
        {
            created.push(Created {
                session: event.session,
                instance: instance.clone(),
                directory: directory.clone(),
                choice: Choice {
                    model: model.clone(),
                    effort: *effort,
                },
            });
        }
        sessions.entry(event.session).or_default().push(event);
    }
    created.into_iter().filter_map(move |session| {
        let events = sessions.remove(&session.session)?;
        Some((session, events))
    })
}

#[must_use]
pub fn events_of(session: SessionId, history: &[Event]) -> Vec<Event> {
    history
        .iter()
        .filter(|event| event.session == session)
        .cloned()
        .collect()
}

impl SnapshotPlan {
    #[must_use]
    pub fn snapshotted(self, commit: Result<String, String>) -> EventKind {
        match commit {
            Ok(made) => EventKind::SnapshotRecorded {
                snapshot: self.snapshot(made),
            },
            Err(err) => EventKind::Error {
                message: format!("interrupted turn snapshot failed: {err}"),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Append(EventKind),
    Barrier,
    Snapshot(SnapshotPlan),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    pub choice: Choice,
    pub talked: bool,
    pub steps: Vec<Step>,
}

#[must_use]
pub fn restarted() -> CloseReason {
    CloseReason::Stopped {
        reason: String::from("the host restarted"),
    }
}

impl Recovery {
    #[must_use]
    pub fn of(created: Choice, events: &[Event]) -> Self {
        Self {
            choice: replay_choice(created, events),
            talked: events.iter().any(|event| {
                matches!(event.kind, EventKind::UserMessage { .. })
            }),
            steps: recovery_steps(events),
        }
    }
}

fn recovery_steps(events: &[Event]) -> Vec<Step> {
    let mut steps = open_requests(events)
        .into_iter()
        .map(|request| {
            Step::Append(EventKind::RequestResolved {
                request,
                resolution: Resolution::Withdrawn,
            })
        })
        .collect::<Vec<_>>();
    if turn_running(events.iter()) {
        if let Some(turn) = Book::replay(events).plan_snapshot() {
            steps.extend([Step::Barrier, Step::Snapshot(turn)]);
        }
        steps.push(Step::Append(EventKind::TurnCompleted {
            outcome: TurnOutcome::Interrupted,
        }));
    }
    if agent_running(events) {
        steps.push(Step::Append(EventKind::SessionClosed {
            reason: restarted(),
        }));
    }
    if finish_interrupted(events) {
        steps.push(Step::Append(EventKind::FinishInterrupted));
    }
    steps
}

pub(crate) fn finish_interrupted(events: &[Event]) -> bool {
    events
        .iter()
        .fold(crate::finish::FinishState::Ready, |state, event| {
            state.after(&event.kind)
        })
        == crate::finish::FinishState::Finishing
}

fn open_requests(events: &[Event]) -> Vec<RequestId> {
    let resolved = events
        .iter()
        .filter_map(|event| match &event.kind {
            EventKind::RequestResolved { request, .. } => Some(*request),
            _ => None,
        })
        .collect::<Vec<RequestId>>();
    events
        .iter()
        .filter_map(|event| event.kind.opened_request())
        .filter(|request| !resolved.contains(request))
        .collect()
}

pub(crate) fn turn_running<'a>(
    events: impl DoubleEndedIterator<Item = &'a Event>,
) -> bool {
    events
        .rev()
        .find_map(|event| event.kind.turn_activity())
        .unwrap_or(false)
}

fn agent_running(events: &[Event]) -> bool {
    events
        .iter()
        .rev()
        .find_map(|event| agent_activity(&event.kind))
        .unwrap_or(false)
}

pub(crate) const fn agent_activity(kind: &EventKind) -> Option<bool> {
    match kind {
        EventKind::SessionClosed { .. } | EventKind::SessionRemoved { .. } => {
            Some(false)
        }
        EventKind::SessionCreated { .. } | EventKind::SessionReady => {
            Some(true)
        }
        _ => None,
    }
}

fn replay_choice(created: Choice, events: &[Event]) -> Choice {
    events
        .iter()
        .fold(created, |current, event| match &event.kind {
            EventKind::ModelChanged { model, effort, .. } => Choice {
                model: model.clone(),
                effort: *effort,
            },
            EventKind::EffortChanged { effort } => Choice {
                effort: Some(*effort),
                ..current
            },
            _ => current,
        })
}

#[cfg(test)]
mod tests;
