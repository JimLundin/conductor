use agents::Answer;
use agents::{Exit, Note};
use serde_json::{Value, json};

use super::{
    After, CallRequest, Command, Effect, FAILURE_TEXT, Failure, Input, Problem,
    Session, Then,
};
use crate::{
    ClaudeEvent, ControlCall, Outbound, PermissionDecision,
    PermissionRequestId, encode,
};

type Step = Effect<u8, char, &'static str>;

fn walk(
    session: &mut Session<u8>,
    inputs: Vec<Input<u8, char, &'static str>>,
) -> Vec<Vec<Step>> {
    inputs
        .into_iter()
        .map(|input| session.step(input))
        .collect()
}

fn line(value: &Value) -> Input<u8, char, &'static str> {
    Input::Read(Ok(Some(value.to_string())))
}

fn task(subtype: &str, id: &str, task_type: &str) -> Value {
    json!({
        "type": "system",
        "subtype": subtype,
        "task_id": id,
        "tool_use_id": "toolu_1",
        "description": "look around",
        "task_type": task_type,
        "status": "completed",
        "summary": "",
        "session_id": "s1",
    })
}

#[test]
fn only_a_sub_agents_task_ends_as_a_sub_agent() {
    let mut session = Session::<u8>::default();
    let ended = |effects: &[Step]| match effects {
        [Effect::Emit(ClaudeEvent::SubagentStarted { agent, .. })] => {
            format!("started {agent}")
        }
        [Effect::Emit(ClaudeEvent::SubagentEnded { agent, .. })] => {
            format!("ended {agent}")
        }
        [Effect::Emit(ClaudeEvent::Unknown(_))] => String::from("unknown"),
        other => format!("{other:?}"),
    };
    let seen = walk(
        &mut session,
        Vec::from([
            line(&task("task_started", "a1", "local_agent")),
            line(&task("task_started", "b1", "local_bash")),
            line(&task("task_notification", "b1", "local_bash")),
            line(&task("task_notification", "a1", "local_agent")),
        ]),
    );
    assert_eq!(
        seen.iter()
            .map(|effects| ended(effects))
            .collect::<Vec<String>>(),
        ["started a1", "unknown", "unknown", "ended a1"].map(String::from)
    );
}

#[test]
fn child_permissions_follow_the_parent_call_or_the_childs_tool_call() {
    let mut session = Session::default();
    let mut from_parent = permission("perm-parent");
    from_parent["parent_tool_use_id"] = json!("toolu_1");
    let mut from_tool = permission("perm-tool");
    from_tool["request"]["tool_use_id"] = json!("child-shell");
    let seen = walk(
        &mut session,
        vec![
            line(&task("task_started", "child", "local_agent")),
            line(&from_parent),
            line(&json!({
                "type": "assistant",
                "parent_tool_use_id": "toolu_1",
                "message": {"content": [
                    {"type":"tool_use","id":"child-shell","name":"Bash","input":{"command":"ls"}}
                ]},
            })),
            line(&from_tool),
        ],
    );
    for reply in [&seen[1], &seen[3]] {
        assert!(
            matches!(reply.as_slice(), [Effect::Emit(ClaudeEvent::PermissionRequested {
            agent: Some(agent), ..
        })] if agent == "child")
        );
    }
}

fn written(msg: Outbound, then: Then<u8>) -> Step {
    Effect::Write {
        line: encode(msg).unwrap_or_else(|error| error.to_string()),
        then,
    }
}

fn interrupt(request_id: &str) -> Outbound {
    Outbound::Control {
        request_id: String::from(request_id),
        call: ControlCall::Interrupt,
    }
}

fn exit() -> Exit {
    Exit::Status(String::from("exit status: 0"))
}

fn control(reply: u8) -> Input<u8, char, &'static str> {
    Input::Command(Command::Call(CallRequest::Control {
        call: ControlCall::Interrupt,
        reply,
    }))
}

fn sent(request_id: &str, reply: u8) -> Then<u8> {
    Then::Control {
        request_id: String::from(request_id),
        call: ControlCall::Interrupt,
        reply,
    }
}

fn permission(id: &str) -> Value {
    json!({
        "type": "control_request",
        "request_id": id,
        "request": {
            "subtype": "can_use_tool",
            "tool_name": "Bash",
            "input": { "command": "ls" },
            "tool_use_id": "toolu_1",
        },
    })
}

#[test]
fn a_control_request_waits_for_its_response_by_request_id() {
    let mut session = Session::default();
    let seen = walk(
        &mut session,
        Vec::from([
            control(1),
            Input::Wrote {
                then: sent("req_1", 1),
                outcome: Ok(()),
            },
            control(2),
            Input::Wrote {
                then: sent("req_2", 2),
                outcome: Ok(()),
            },
            line(&json!({
                "type": "control_response",
                "response": {
                    "subtype": "error",
                    "request_id": "req_2",
                    "error": "busy",
                },
            })),
            line(&json!({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": "req_1",
                    "response": { "ok": true },
                },
            })),
            line(&json!({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": "req_1",
                },
            })),
        ]),
    );
    assert_eq!(
        seen,
        Vec::from([
            Vec::from([written(interrupt("req_1"), sent("req_1", 1))]),
            Vec::new(),
            Vec::from([written(interrupt("req_2"), sent("req_2", 2))]),
            Vec::new(),
            Vec::from([Effect::Reply(
                2,
                Err(Failure::Protocol(Problem::Control {
                    subtype: String::from("interrupt"),
                    message: String::from("busy"),
                }))
            )]),
            Vec::from([Effect::Reply(1, Ok(json!({ "ok": true })))]),
            Vec::from([Effect::Log(Note::UnknownResponse {
                provider: crate::PROVIDER,
                request: String::from("req_1"),
            })]),
        ])
    );
}

#[test]
fn a_failed_write_fails_its_command_and_a_refusal_is_only_logged() {
    let mut session = Session::default();
    let seen = walk(
        &mut session,
        Vec::from([
            Input::Wrote {
                then: sent("req_1", 1),
                outcome: Err("broken pipe"),
            },
            Input::Wrote {
                then: Then::User(2),
                outcome: Err("broken pipe"),
            },
            Input::Wrote {
                then: Then::Refusal {
                    subtype: String::from("hook_callback"),
                },
                outcome: Err("broken pipe"),
            },
        ]),
    );
    assert_eq!(
        seen,
        Vec::from([
            Vec::from([Effect::Reply(1, Err(Failure::Io("broken pipe")))]),
            Vec::from([Effect::Reply(2, Err(Failure::Io("broken pipe")))]),
            Vec::from([Effect::Log(Note::Unwritten {
                provider: crate::PROVIDER,
                writing: String::from("refusing hook_callback"),
                error: String::from("claude i/o: broken pipe"),
            })]),
        ])
    );
}

#[test]
fn an_unsupported_control_request_gets_an_error_reply() {
    let mut session = Session::<u8>::default();
    let seen: Vec<Step> = session.step(line(&json!({
        "type": "control_request",
        "request_id": "cli_1",
        "request": { "subtype": "hook_callback" },
    })));
    let message = "unsupported control request subtype: hook_callback";
    assert_eq!(
        seen,
        Vec::from([
            Effect::Log(Note::Unsupported {
                provider: crate::PROVIDER,
                request: String::from("hook_callback"),
            }),
            written(
                Outbound::ControlError {
                    request_id: String::from("cli_1"),
                    message: String::from(message),
                },
                Then::Refusal {
                    subtype: String::from("hook_callback"),
                },
            )
        ])
    );
}

#[test]
fn a_permission_can_be_answered_after_an_invalid_decision() {
    let mut session = Session::default();
    let respond = |decision, reply| {
        Input::Command(Command::Call(CallRequest::Respond {
            id: PermissionRequestId(String::from("perm_1")),
            decision,
            reply,
        }))
    };
    let seen = walk(
        &mut session,
        Vec::from([
            line(&permission("perm_1")),
            respond(PermissionDecision::Answer(Vec::new()), 1),
            respond(PermissionDecision::Allow, 2),
        ]),
    );
    assert!(matches!(seen.as_slice(), [
        _,
        invalid,
        valid,
    ] if matches!(invalid.as_slice(), [Effect::Reply(1, Err(Failure::Json(_)))])
        && matches!(valid.as_slice(), [Effect::Write { then: Then::Answer(2), .. }])));
}

#[test]
fn a_question_can_be_answered_after_a_wrong_answer_count()
-> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::default();
    let mut question = permission("question_1");
    question["request"]["tool_name"] = json!("AskUserQuestion");
    question["request"]["input"] = json!({
        "questions": [{
            "question": "Which color?",
            "header": "Color",
            "options": [{"label": "Blue", "description": "Cool"}],
            "multiSelect": false,
        }],
    });
    let respond = |answers, reply| {
        Input::Command(Command::Call(CallRequest::Respond {
            id: PermissionRequestId(String::from("question_1")),
            decision: PermissionDecision::Answer(answers),
            reply,
        }))
    };
    let seen = walk(
        &mut session,
        Vec::from([
            line(&question),
            respond(Vec::new(), 1),
            respond(Vec::from([Answer(Vec::from([String::from("Blue")]))]), 2),
        ]),
    );
    assert!(matches!(
        seen[1].as_slice(),
        [Effect::Reply(1, Err(Failure::Json(_)))]
    ));
    let [
        Effect::Write {
            line: wire,
            then: Then::Answer(2),
        },
    ] = seen[2].as_slice()
    else {
        return Err("corrected Claude answer was not written".into());
    };
    let wire_answer = serde_json::from_str::<Value>(wire)?;
    assert_eq!(
        wire_answer.pointer("/response/request_id"),
        Some(&json!("question_1"))
    );
    assert_eq!(
        wire_answer.pointer("/response/response/updatedInput/answers"),
        Some(&json!({"Which color?": "Blue"}))
    );
    Ok(())
}

#[test]
fn a_permission_is_answered_once_and_a_withdrawn_one_not_at_all() {
    let mut session = Session::default();
    let respond = |id: &str, reply| {
        Input::Command(Command::Call(CallRequest::Respond {
            id: PermissionRequestId(String::from(id)),
            decision: PermissionDecision::Allow,
            reply,
        }))
    };
    let seen = walk(
        &mut session,
        Vec::from([
            line(&permission("perm_1")),
            line(&permission("perm_2")),
            line(&json!({
                "type": "control_cancel_request",
                "request_id": "perm_2",
            })),
            respond("perm_1", 1),
            respond("perm_1", 2),
            respond("perm_2", 3),
        ]),
    );
    let unknown = |id: &str, reply| {
        Vec::from([Effect::Reply(
            reply,
            Err(Failure::Protocol(Problem::UnknownPermissionRequest(
                PermissionRequestId(String::from(id)),
            ))),
        )])
    };
    assert_eq!(
        (
            seen.get(3).map(|effects| match effects.as_slice() {
                [Effect::Write { then, .. }] => Some(then.clone()),
                _ => None,
            }),
            &seen[4..],
        ),
        (
            Some(Some(Then::Answer(1))),
            &[unknown("perm_1", 2), unknown("perm_2", 3)][..],
        )
    );
}

#[test]
fn malformed_output_logs_the_parse_error() {
    let mut session = Session::<u8>::default();
    let seen: Vec<Step> = session
        .step(Input::Read(Ok(Some(String::from("private-test-marker")))));
    assert_eq!(
        seen,
        Vec::from([Effect::Log(Note::NotJson {
            provider: crate::PROVIDER,
            error: String::from("expected value at line 1 column 1"),
        })])
    );
}

#[test]
fn stopping_fails_what_waits_and_reports_the_exit_to_a_shutdown() {
    let mut session = Session::default();
    let seen = walk(
        &mut session,
        Vec::from([
            line(&permission("perm_1")),
            Input::Wrote {
                then: sent("req_1", 1),
                outcome: Ok(()),
            },
            Input::Command(Command::Shutdown('a')),
            Input::Stopped {
                stderr: None,
                exit: exit(),
                then: After::Shutdown('a'),
            },
            Input::Command(Command::Shutdown('b')),
            Input::Command(Command::Call(CallRequest::SendUser {
                text: String::from("hi"),
                reply: 2,
            })),
            Input::Command(Command::Call(CallRequest::Respond {
                id: PermissionRequestId(String::from("perm_1")),
                decision: PermissionDecision::Allow,
                reply: 3,
            })),
            Input::Closed,
        ]),
    );
    assert_eq!(
        &seen[2..],
        [
            Vec::from([Effect::Stop(After::Shutdown('a'))]),
            Vec::from([
                Effect::Reply(1, Err(Failure::Exited)),
                Effect::Emit(ClaudeEvent::Exited { status: exit() }),
                Effect::Report('a', exit()),
            ]),
            Vec::from([Effect::Report('b', exit())]),
            Vec::from([Effect::Reply(2, Err(Failure::Exited))]),
            Vec::from([Effect::Reply(
                3,
                Err(Failure::Protocol(Problem::UnknownPermissionRequest(
                    PermissionRequestId(String::from("perm_1"))
                )))
            )]),
            Vec::from([Effect::End]),
        ]
    );
}

#[test]
fn stdout_closing_or_failing_stops_the_process_and_closing_ends_it() {
    let mut session = Session::<u8>::default();
    let seen: Vec<Vec<Step>> = walk(
        &mut session,
        Vec::from([
            Input::Read(Ok(None)),
            Input::Read(Err(String::from("reset"))),
            Input::Closed,
            Input::Stopped {
                stderr: None,
                exit: exit(),
                then: After::End,
            },
        ]),
    );
    assert_eq!(
        seen,
        Vec::from([
            Vec::from([Effect::Stop(After::Nothing)]),
            Vec::from([
                Effect::Log(Note::Unreadable {
                    provider: crate::PROVIDER,
                    error: String::from("reset"),
                }),
                Effect::Stop(After::Nothing)
            ]),
            Vec::from([Effect::Stop(After::End)]),
            Vec::from([
                Effect::Emit(ClaudeEvent::Exited { status: exit() }),
                Effect::End,
            ]),
        ])
    );
}

#[test]
fn failures_read_as_the_driver_errors_they_become() {
    let failures: [Failure<&str>; 4] = [
        Failure::Exited,
        Failure::Io("broken pipe"),
        Failure::Protocol(Problem::Control {
            subtype: String::from("interrupt"),
            message: String::from("busy"),
        }),
        Failure::Protocol(Problem::UnknownPermissionRequest(
            PermissionRequestId(String::from("perm_1")),
        )),
    ];
    assert_eq!(
        failures.map(|failure| failure.describe(&FAILURE_TEXT)),
        [
            "the claude process has exited",
            "claude i/o: broken pipe",
            "claude rejected interrupt: busy",
            "no open permission request with id perm_1",
        ]
        .map(String::from)
    );
}
#[test]
fn failures_are_equal_only_in_kind_and_contents() {
    type Failed = Failure<&'static str>;
    let encode = |text: &str| {
        serde_json::from_str::<Value>(text).err().map(Failed::Json)
    };
    let control = |subtype: &str, message: &str| {
        Failed::Protocol(Problem::Control {
            subtype: String::from(subtype),
            message: String::from(message),
        })
    };
    let unknown = |id: &str| {
        Failed::Protocol(Problem::UnknownPermissionRequest(
            PermissionRequestId(String::from(id)),
        ))
    };
    assert_eq!(Failed::Exited, Failed::Exited);
    assert_ne!(Failed::Exited, Failed::Io("broken pipe"));
    assert_eq!(Failed::Io("broken pipe"), Failed::Io("broken pipe"));
    assert_ne!(Failed::Io("broken pipe"), Failed::Io("closed"));
    assert_eq!(encode("{"), encode("{"));
    assert_ne!(encode("{"), encode("["));
    assert_eq!(control("set_model", "no"), control("set_model", "no"));
    assert_ne!(control("set_model", "no"), control("interrupt", "no"));
    assert_ne!(control("set_model", "no"), control("set_model", "busy"));
    assert_eq!(unknown("a"), unknown("a"));
    assert_ne!(unknown("a"), unknown("b"));
}
