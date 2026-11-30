use super::Book;
use crate::log::{Event, HostSeq};
use crate::session::{EventKind, SessionDirectory, SessionId};
use crate::workspace::{Snapshot, Workspace};
use agents::{ClientName, TurnOutcome};
use vcs::{Repository, WorkingCopy, Worktree};

fn event(seq: u64, kind: EventKind) -> Event {
    Event {
        seq: HostSeq(seq),
        session: SessionId(1),
        kind,
    }
}

fn opening() -> Vec<Event> {
    let path = String::from("/work");
    Vec::from([
        event(
            1,
            EventKind::WorkspaceCreated {
                workspace: Workspace {
                    repository: Repository(path.clone()),
                    original: WorkingCopy(path.clone()),
                    worktree: Worktree(path.clone()),
                    directory: SessionDirectory(path),
                    branch: String::from("conductor/session"),
                },
            },
        ),
        snapshot(2, None, "initial"),
    ])
}

fn snapshot(seq: u64, turn: Option<u64>, commit: &str) -> Event {
    event(
        seq,
        EventKind::SnapshotRecorded {
            snapshot: Snapshot {
                turn_start: turn.map(HostSeq),
                commit: String::from(commit),
            },
        },
    )
}

#[test]
fn unchanged_turns_keep_distinct_records_and_compare_recorded_commits() {
    let mut events = opening();
    events.extend([
        snapshot(8, Some(3), "agent-tip"),
        snapshot(14, Some(10), "agent-tip"),
        snapshot(20, Some(15), "captured"),
    ]);
    let book = Book::replay(&events);
    let comparisons = [8, 14, 20].map(|seq| {
        book.diff(HostSeq(seq))
            .map(|diff| (diff.snapshot, diff.previous, diff.commit))
    });
    assert_eq!(
        comparisons,
        [
            Some((
                HostSeq(8),
                String::from("initial"),
                String::from("agent-tip")
            )),
            Some((
                HostSeq(14),
                String::from("agent-tip"),
                String::from("agent-tip")
            )),
            Some((
                HostSeq(20),
                String::from("agent-tip"),
                String::from("captured")
            )),
        ]
    );
    assert!(book.diff(HostSeq(2)).is_none());
    assert!(book.diff(HostSeq(99)).is_none());
}

#[test]
fn replay_preserves_an_autonomous_attempt_and_distinguishes_its_successor() {
    let mut events = opening();
    let start = EventKind::NativeTurnStarted { turn_start: None };
    let attempt = |events: &[Event]| {
        Book::replay(events)
            .plan_snapshot()
            .map(|plan| plan.attempt.0)
    };
    events.push(event(3, start.clone()));
    assert_eq!(attempt(&events).as_deref(), Some("autonomous-1"));
    events.push(event(
        4,
        EventKind::TurnCompleted {
            outcome: TurnOutcome::Completed,
        },
    ));
    assert_eq!(attempt(&events).as_deref(), Some("autonomous-1"));
    events.push(snapshot(5, None, "first"));
    events.push(event(6, start));
    assert_eq!(attempt(&events).as_deref(), Some("autonomous-2"));
}

#[test]
fn replay_keeps_uncaptured_work_until_its_commit_is_recorded() {
    let mut events = opening();
    events.extend([
        event(
            3,
            EventKind::UserMessage {
                text: String::from("work"),
                by: ClientName(String::from("owner")),
            },
        ),
        event(
            4,
            EventKind::NativeTurnStarted {
                turn_start: Some(HostSeq(3)),
            },
        ),
        event(
            5,
            EventKind::TurnCompleted {
                outcome: TurnOutcome::Completed,
            },
        ),
    ]);
    assert_eq!(
        Book::replay(&events)
            .plan_snapshot()
            .map(|plan| plan.turn_start),
        Some(Some(HostSeq(3)))
    );
    events.push(snapshot(6, Some(3), "captured"));
    assert!(Book::replay(&events).plan_snapshot().is_none());
}
