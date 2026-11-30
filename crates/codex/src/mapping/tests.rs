use agents::{
    Answer, ChecklistEntry, ChecklistStatus, Decision as Chosen, Output,
    Question, QuestionOption, Selection, ToolCallId, ToolKind,
};
use agents::{NativeRequest, Reply, Step};

use super::{codex_answer, codex_steps};
use crate::{
    ApprovalId, ApprovalKind, CodexEvent, Decision, PermissionAsk, ThreadEvent,
    ThreadId, TurnId,
};

struct Case {
    got: Vec<Step>,
    want: Vec<Step>,
}

fn on_thread(event: ThreadEvent) -> Vec<Step> {
    codex_steps(CodexEvent::Thread {
        thread: ThreadId(String::from("th_1")),
        event,
    })
}

fn turn() -> TurnId {
    TurnId(String::from("tu_1"))
}

fn step() -> ChecklistEntry {
    ChecklistEntry {
        text: String::from("write a.txt"),
        status: ChecklistStatus::InProgress,
    }
}

fn color() -> Question {
    Question {
        header: String::from("Color"),
        text: String::from("Which color?"),
        options: Vec::from([QuestionOption {
            label: String::from("Blue"),
            description: String::from("Cool"),
        }]),
        selection: Selection::One,
    }
}

#[test]
fn each_reply_maps_to_codexs_answer() {
    let answers = Vec::from([Answer(Vec::from([String::from("Blue")]))]);
    let replies = Vec::from([
        Reply::Decide(Chosen::Approve),
        Reply::Decide(Chosen::ApproveForSession),
        Reply::Decide(Chosen::Deny),
        Reply::Answer(answers.clone()),
    ]);
    assert_eq!(
        replies
            .into_iter()
            .map(codex_answer)
            .collect::<Vec<Decision>>(),
        Vec::from([
            Decision::Accept,
            Decision::AcceptForSession,
            Decision::Decline,
            Decision::Answer(answers),
        ])
    );
}

#[test]
fn reasoning_and_plans_map_to_their_steps() {
    assert_cases([
        Case {
            got: on_thread(ThreadEvent::ReasoningDelta {
                turn: turn(),
                text: String::from("**Plan**"),
            }),
            want: Vec::from([Step::Emit(Output::ReasoningDelta {
                text: String::from("**Plan**"),
            })]),
        },
        Case {
            got: on_thread(ThreadEvent::Reasoning {
                turn: turn(),
                text: String::from("**Plan**\n\nList it."),
            }),
            want: Vec::from([Step::Emit(Output::Reasoning {
                text: String::from("**Plan**\n\nList it."),
            })]),
        },
        Case {
            got: on_thread(ThreadEvent::Reasoning {
                turn: turn(),
                text: String::new(),
            }),
            want: Vec::new(),
        },
        Case {
            got: on_thread(ThreadEvent::PlanUpdated {
                turn: turn(),
                steps: Vec::from([step()]),
            }),
            want: Vec::from([Step::Checklist(Vec::from([step()]))]),
        },
    ]);
}

#[test]
fn codex_requests_map_to_their_steps() {
    assert_cases([
        Case {
            got: on_thread(ThreadEvent::ApprovalRequested {
                id: ApprovalId(String::from("integer:1")),
                turn: turn(),
                item: String::from("exec-2"),
                kind: ApprovalKind::Command {
                    command: Some(String::from("touch ~/b.txt")),
                    cwd: None,
                    reason: Some(String::from(
                        "needs to write outside the workspace",
                    )),
                },
            }),
            want: Vec::from([Step::Open {
                agent: None,
                native: NativeRequest(String::from("integer:1")),
                call: ToolCallId(String::from("exec-2")),
                tool: ToolKind::Command {
                    command: String::from("touch ~/b.txt"),
                },
                reason: Some(String::from(
                    "needs to write outside the workspace",
                )),
                for_session: Some(String::from("touch ~/b.txt")),
            }]),
        },
        Case {
            got: on_thread(ThreadEvent::ApprovalRequested {
                id: ApprovalId(String::from("integer:2")),
                turn: turn(),
                item: String::from("exec-3"),
                kind: ApprovalKind::Permissions {
                    reason: Some(String::from("to fetch the crate")),
                    asks: Vec::from([
                        PermissionAsk::Network,
                        PermissionAsk::Write(Vec::from([
                            String::from("/home/u/.cargo"),
                            String::from("/tmp"),
                        ])),
                    ]),
                },
            }),
            want: Vec::from([Step::Open {
                agent: None,
                native: NativeRequest(String::from("integer:2")),
                call: ToolCallId(String::from("exec-3")),
                tool: ToolKind::Other {
                    name: String::from("permissions"),
                    detail: String::from(
                        "network access; write to /home/u/.cargo, /tmp",
                    ),
                },
                reason: Some(String::from("to fetch the crate")),
                for_session: Some(String::from(
                    "network access; write to /home/u/.cargo, /tmp",
                )),
            }]),
        },
        Case {
            got: on_thread(ThreadEvent::ApprovalRequested {
                id: ApprovalId(String::from("integer:0")),
                turn: turn(),
                item: String::from("exec-1"),
                kind: ApprovalKind::UserInput {
                    questions: Vec::from([color()]),
                },
            }),
            want: Vec::from([Step::Ask {
                agent: None,
                native: NativeRequest(String::from("integer:0")),
                questions: Vec::from([color()]),
            }]),
        },
        Case {
            got: on_thread(ThreadEvent::SecretQuestionDeclined {
                turn: turn(),
            }),
            want: Vec::from([Step::Emit(Output::Error {
                message: String::from(
                    "Codex asked for an answer it would keep secret. Conductor can't keep answers secret, so it declined the question.",
                ),
            })]),
        },
    ]);
}

fn assert_cases<const N: usize>(cases: [Case; N]) {
    let (got, want) = cases
        .into_iter()
        .map(|case| (case.got, case.want))
        .unzip::<Vec<Step>, Vec<Step>, Vec<Vec<Step>>, Vec<Vec<Step>>>();
    assert_eq!(got, want);
}
