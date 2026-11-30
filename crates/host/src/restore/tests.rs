use crate::log::{Event, HostSeq};
use crate::registry::InstanceId;
use crate::session::SessionDirectory;
use crate::session::{EventKind, RequestId, Resolution, SessionId};
use crate::workspace::{Snapshot, Workspace};
use agents::{
    ClientName, Effort, ModelId, Provider, ToolCallId, ToolKind, TurnOutcome,
};
use vcs::{Repository, WorkingCopy, Worktree};

use super::{Created, Recovery, SnapshotPlan, Step, histories};
use crate::session::Choice;

fn event(seq: u64, session: u128, kind: EventKind) -> Event {
    Event {
        seq: HostSeq(seq),
        session: SessionId(session),
        kind,
    }
}

fn opened(request: u64) -> EventKind {
    EventKind::RequestOpened {
        request: RequestId(request),
        call: ToolCallId(String::from("tool")),
        tool: ToolKind::Other {
            name: String::from("test"),
            detail: String::new(),
        },
        reason: None,
        for_session: None,
    }
}

fn started() -> EventKind {
    EventKind::SessionCreated {
        instance: InstanceId::named(
            Provider::new("codex"),
            "https://gw.example",
        ),
        directory: SessionDirectory(String::from("/work")),
        by: ClientName(String::from("phone")),
        model: None,
        effort: None,
    }
}

#[test]
fn a_session_mid_turn_withdraws_open_requests_and_is_interrupted_and_closed() {
    let history = Vec::from([
        event(1, 1, started()),
        event(2, 2, started()),
        event(3, 1, EventKind::SessionReady),
        event(
            4,
            1,
            EventKind::UserMessage {
                text: String::from("hi"),
                by: ClientName(String::from("phone")),
            },
        ),
        event(5, 1, opened(1)),
        event(6, 1, opened(2)),
        event(
            7,
            1,
            EventKind::RequestResolved {
                request: RequestId(1),
                resolution: Resolution::Withdrawn,
            },
        ),
        event(
            8,
            1,
            EventKind::EffortChanged {
                effort: agents::Effort::High,
            },
        ),
    ]);
    let choice = Choice {
        model: None,
        effort: None,
    };
    let sessions = histories(history).collect::<Vec<_>>();
    assert_eq!(
        sessions
            .iter()
            .map(|(created, _)| created.session)
            .collect::<Vec<_>>(),
        [SessionId(1), SessionId(2)]
    );
    assert_eq!(
        sessions.first().map(|(created, _)| created),
        Some(&Created {
            session: SessionId(1),
            instance: InstanceId::named(
                Provider::new("codex"),
                "https://gw.example"
            ),
            directory: SessionDirectory(String::from("/work")),
            choice: choice.clone(),
        })
    );
    assert_eq!(
        Recovery::of(choice, &sessions[0].1),
        Recovery {
            choice: Choice {
                model: None,
                effort: Some(agents::Effort::High),
            },
            talked: true,
            steps: Vec::from([withdrawn(2), interrupted(), closed()]),
        }
    );
}

fn turn() -> SnapshotPlan {
    let path = String::from("/work");
    SnapshotPlan {
        workspace: Workspace {
            repository: Repository(path.clone()),
            original: WorkingCopy(path.clone()),
            worktree: Worktree(path.clone()),
            directory: SessionDirectory(path),
            branch: String::from("conductor/1"),
        },
        turn_start: Some(HostSeq(9)),
        attempt: vcs::command::SnapshotAttempt(String::from("turn-9")),
    }
}

fn withdrawn(request: u64) -> Step {
    Step::Append(EventKind::RequestResolved {
        request: RequestId(request),
        resolution: Resolution::Withdrawn,
    })
}

fn interrupted() -> Step {
    Step::Append(EventKind::TurnCompleted {
        outcome: TurnOutcome::Interrupted,
    })
}

fn closed() -> Step {
    Step::Append(EventKind::SessionClosed {
        reason: super::restarted(),
    })
}

#[test]
fn a_restart_withdraws_snapshots_interrupts_and_closes_in_order() {
    let history = [
        event(1, 1, started()),
        event(
            2,
            1,
            EventKind::WorkspaceCreated {
                workspace: turn().workspace,
            },
        ),
        event(3, 1, EventKind::FinishStarted),
        event(
            9,
            1,
            EventKind::UserMessage {
                text: String::from("summarize"),
                by: ClientName(String::from("phone")),
            },
        ),
        event(10, 1, opened(2)),
        event(11, 1, opened(3)),
    ];
    let choice = Choice {
        model: None,
        effort: None,
    };
    assert_eq!(
        Recovery::of(choice, &history).steps,
        [
            withdrawn(2),
            withdrawn(3),
            Step::Barrier,
            Step::Snapshot(turn()),
            interrupted(),
            closed(),
            Step::Append(EventKind::FinishInterrupted),
        ]
    );
}

#[test]
fn a_capture_records_its_snapshot_or_why_it_failed() {
    assert_eq!(
        [
            turn().snapshotted(Ok(String::from("made"))),
            turn().snapshotted(Err(String::from("git broke"))),
        ],
        [
            EventKind::SnapshotRecorded {
                snapshot: Snapshot {
                    turn_start: Some(HostSeq(9)),
                    commit: String::from("made"),
                },
            },
            EventKind::Error {
                message: String::from(
                    "interrupted turn snapshot failed: git broke"
                ),
            },
        ]
    );
}

#[test]
fn a_restart_snapshots_a_running_turn_and_leaves_a_finished_one() {
    let user = EventKind::UserMessage {
        text: String::from("edit"),
        by: ClientName(String::from("phone")),
    };
    let mut history = Vec::from([
        event(1, 1, started()),
        event(
            2,
            1,
            EventKind::WorkspaceCreated {
                workspace: turn().workspace,
            },
        ),
        event(
            3,
            1,
            EventKind::SnapshotRecorded {
                snapshot: Snapshot {
                    turn_start: None,
                    commit: String::from("c0"),
                },
            },
        ),
        event(4, 1, EventKind::SessionReady),
        event(
            5,
            1,
            EventKind::ModelChanged {
                model: Some(ModelId(String::from("small"))),
                effort: Some(Effort::Low),
                reason: String::from("not offered"),
            },
        ),
        event(6, 1, user),
    ]);
    let recovery = |steps| Recovery {
        choice: Choice {
            model: Some(ModelId(String::from("small"))),
            effort: Some(Effort::Low),
        },
        talked: true,
        steps,
    };
    let none = Choice {
        model: None,
        effort: None,
    };
    let active = recovery(Vec::from([
        Step::Barrier,
        Step::Snapshot(SnapshotPlan {
            turn_start: Some(HostSeq(6)),
            attempt: vcs::command::SnapshotAttempt(String::from("turn-6")),
            ..turn()
        }),
        interrupted(),
        closed(),
    ]));
    assert_eq!(Recovery::of(none.clone(), &history), active);
    history.push(event(
        7,
        1,
        EventKind::NativeTurnStarted {
            turn_start: Some(HostSeq(6)),
        },
    ));
    assert_eq!(Recovery::of(none.clone(), &history), active);
    history.push(event(
        8,
        1,
        EventKind::TurnCompleted {
            outcome: TurnOutcome::Completed,
        },
    ));
    assert_eq!(
        Recovery::of(none, &history),
        recovery(Vec::from([closed()]))
    );
}

#[test]
fn a_closed_idle_session_needs_nothing() {
    let events = Vec::from([
        event(1, 1, started()),
        event(
            2,
            1,
            EventKind::SessionClosed {
                reason: super::restarted(),
            },
        ),
    ]);
    let choice = Choice {
        model: None,
        effort: None,
    };
    assert_eq!(
        Recovery::of(choice.clone(), &events),
        Recovery {
            choice,
            talked: false,
            steps: Vec::new(),
        }
    );
}
