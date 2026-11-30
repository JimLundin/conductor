use crate::log::{Event, HostSeq};
use crate::prelude::*;
use crate::session::EventKind;
use crate::workspace::{Snapshot, Workspace};
use agents::TurnOutcome;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotPlan {
    pub workspace: Workspace,
    pub(crate) turn_start: Option<HostSeq>,
    pub attempt: vcs::command::SnapshotAttempt,
}

impl SnapshotPlan {
    #[must_use]
    pub fn snapshot(self, commit: String) -> Snapshot {
        Snapshot {
            turn_start: self.turn_start,
            commit,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared {
    pub workspace: Workspace,
    pub snapshot: HostSeq,
    pub commit: String,
    pub previous: String,
}

enum PendingTurn {
    Accepted(HostSeq),
    Started(Option<HostSeq>),
}

#[derive(Default)]
pub struct Book {
    workspace: Option<Workspace>,
    snapshots: Vec<(HostSeq, Snapshot)>,
    pending: Option<PendingTurn>,
    native_turns: u64,
}

impl Book {
    #[must_use]
    pub fn replay(events: &[Event]) -> Self {
        let mut book = Self::default();
        for event in events {
            match &event.kind {
                EventKind::UserMessage { .. } => book.accept_message(event.seq),
                EventKind::SnapshotRecorded { snapshot } => {
                    book.record(event.seq, snapshot.clone());
                }
                kind => book.apply_kind(kind),
            }
        }
        book
    }

    #[must_use]
    pub const fn workspace(&self) -> Option<&Workspace> {
        self.workspace.as_ref()
    }

    pub const fn accept_message(&mut self, seq: HostSeq) {
        self.pending = Some(PendingTurn::Accepted(seq));
    }

    pub fn apply_kind(&mut self, kind: &EventKind) {
        match kind {
            EventKind::WorkspaceCreated { workspace } => {
                self.workspace = Some(workspace.clone());
            }
            EventKind::NativeTurnStarted { turn_start } => {
                self.native_turns += 1;
                self.pending = Some(PendingTurn::Started(*turn_start));
            }
            EventKind::TurnCompleted {
                outcome: TurnOutcome::Failed { .. },
            } if matches!(self.pending, Some(PendingTurn::Accepted(_))) => {
                self.pending = None;
            }
            _ => {}
        }
    }

    pub fn record(&mut self, seq: HostSeq, snapshot: Snapshot) {
        self.snapshots.push((seq, snapshot));
        self.pending = None;
    }

    #[must_use]
    pub fn plan_snapshot(&self) -> Option<SnapshotPlan> {
        let turn_start = match self.pending.as_ref()? {
            PendingTurn::Accepted(seq) => Some(*seq),
            PendingTurn::Started(seq) => *seq,
        };
        let attempt = turn_start.map_or_else(
            || alloc::format!("autonomous-{}", self.native_turns),
            |seq| alloc::format!("turn-{}", seq.0),
        );
        Some(SnapshotPlan {
            workspace: self.workspace.clone()?,
            turn_start,
            attempt: vcs::command::SnapshotAttempt(attempt),
        })
    }

    #[must_use]
    pub fn diff(&self, seq: HostSeq) -> Option<Compared> {
        let pair = self.snapshots.windows(2).find(|pair| pair[1].0 == seq)?;
        Some(Compared {
            workspace: self.workspace.clone()?,
            snapshot: seq,
            commit: pair[1].1.commit.clone(),
            previous: pair[0].1.commit.clone(),
        })
    }
}
#[cfg(test)]
mod tests;
