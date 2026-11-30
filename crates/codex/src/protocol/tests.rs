use std::collections::{BTreeMap, BTreeSet};

use agents::{Answer, Effort, Question, QuestionOption, Selection};
use serde_json::Value;

use super::{
    AnswerError, AnswerShape, ApprovalId, ApprovalKind, ApprovalPolicy, Call,
    CodexEvent, Decision, Inbound, Outbound, PermissionAsk, RequestId, Sandbox,
    ThreadEvent, ThreadId, ThreadOptions, TurnId, answer, encode, encoded,
    parse_line,
};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

fn json(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(text)
}

fn sent(msg: Outbound) -> serde_json::Result<Value> {
    json(&encode(msg)?)
}

fn request(call: Call) -> serde_json::Result<Value> {
    sent(Outbound::Request { id: 7, call })
}

fn opts() -> ThreadOptions {
    ThreadOptions {
        instructions: Some(String::from("Be brief.")),
        cwd: "/tmp/s2-scratch".into(),
        model: Some(String::from("gpt-6-luna")),
        effort: Some(Effort::Low),
        approval_policy: ApprovalPolicy::OnRequest,
        sandbox: Sandbox::ReadOnly,
    }
}

#[test]
fn request_ids_accept_only_integer_and_string_shapes() -> TestResult<()> {
    let cases = Vec::from([
        ("0", Some(RequestId::Integer(0))),
        ("-9", Some(RequestId::Integer(9_i64.wrapping_neg()))),
        (r#""rpc-1""#, Some(RequestId::String(String::from("rpc-1")))),
        ("1.0", None),
        ("9223372036854775808", None),
        ("true", None),
        ("null", None),
        ("{}", None),
    ]);
    assert_eq!(
        cases
            .iter()
            .map(|(wire, _)| json(wire).map(|read| RequestId::read(&read)))
            .collect::<serde_json::Result<Vec<Option<RequestId>>>>()?,
        cases
            .into_iter()
            .map(|(_, expected)| expected)
            .collect::<Vec<Option<RequestId>>>()
    );
    Ok(())
}

#[test]
fn replies_keep_a_null_result_and_a_string_id()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        encode(Outbound::Answer {
            rpc_id: RequestId::String(String::from("rpc-1")),
            result: Value::Null,
        })?,
        r#"{"id":"rpc-1","result":null}"#
    );
    Ok(())
}

#[test]
fn thread_start_omits_absent_model_thread_effort_and_instructions()
-> TestResult<()> {
    let options = ThreadOptions {
        model: None,
        effort: None,
        instructions: None,
        ..opts()
    };
    assert_eq!(
        request(Call::ThreadStart(options))?,
        json(
            r#"{"id":7,"method":"thread/start","params":{
            "approvalPolicy":"on-request","sandbox":"read-only","cwd":"/tmp/s2-scratch",
            "config":{"features":{"default_mode_request_user_input":true},
            "model_reasoning_summary":"auto",
            "tools":{"update_plan":{"enabled":true}}}}}"#
        )?
    );
    Ok(())
}

#[test]
fn initialize_opts_into_the_experimental_api() -> TestResult<()> {
    assert_eq!(
        request(Call::Initialize)?,
        json(&format!(
            r#"{{"id": 7, "method": "initialize", "params": {{
            "clientInfo": {{"name": "conductor", "version": "{}"}},
            "capabilities": {{"experimentalApi": true}}}}}}"#,
            env!("CARGO_PKG_VERSION")
        ))?
    );
    assert_eq!(
        sent(Outbound::Initialized)?,
        json(r#"{"method": "initialized"}"#)?
    );
    Ok(())
}

#[test]
fn thread_start_and_resume_carry_policy_sandbox_and_effort() -> TestResult<()> {
    assert_eq!(
        request(Call::ThreadStart(opts()))?,
        json(
            r#"{"id": 7, "method": "thread/start", "params": {
            "approvalPolicy": "on-request", "sandbox": "read-only", "cwd": "/tmp/s2-scratch",
            "model": "gpt-6-luna", "developerInstructions": "Be brief.",
            "config": {"model_reasoning_effort": "low",
            "model_reasoning_summary": "auto", "features": {"default_mode_request_user_input": true},
            "tools": {"update_plan": {"enabled": true}}}}}"#
        )?
    );
    assert_eq!(
        request(Call::ThreadResume(ThreadId(String::from("th_1")), opts()))?,
        json(
            r#"{"id": 7, "method": "thread/resume", "params": {
            "threadId": "th_1", "approvalPolicy": "on-request", "sandbox": "read-only",
            "cwd": "/tmp/s2-scratch", "model": "gpt-6-luna",
            "developerInstructions": "Be brief.",
            "config": {"model_reasoning_effort": "low",
            "model_reasoning_summary": "auto", "features": {"default_mode_request_user_input": true},
            "tools": {"update_plan": {"enabled": true}}}}}"#
        )?
    );
    Ok(())
}

#[test]
fn turn_requests() -> TestResult<()> {
    assert_eq!(
        request(Call::TurnStart {
            thread: ThreadId(String::from("th_1")),
            text: String::from("create a.txt"),
            effort: None,
        })?,
        json(
            r#"{"id": 7, "method": "turn/start", "params": {
            "threadId": "th_1", "input": [{"type": "text", "text": "create a.txt"}]}}"#
        )?
    );
    assert_eq!(
        request(Call::TurnStart {
            thread: ThreadId(String::from("th_1")),
            text: String::from("pong"),
            effort: Some(Effort::High),
        })?,
        json(
            r#"{"id": 7, "method": "turn/start", "params": {
            "threadId": "th_1", "input": [{"type": "text", "text": "pong"}],
            "effort": "high"}}"#
        )?
    );
    assert_eq!(
        request(Call::TurnInterrupt {
            thread: ThreadId(String::from("th_1")),
            turn: TurnId(String::from("tu_2"))
        })?,
        json(
            r#"{"id": 7, "method": "turn/interrupt", "params": {"threadId": "th_1", "turnId": "tu_2"}}"#
        )?
    );
    assert_eq!(
        request(Call::ModelList)?,
        json(r#"{"id": 7, "method": "model/list", "params": {}}"#)?
    );
    Ok(())
}

fn answered(shape: &AnswerShape, decision: Decision) -> TestResult<Value> {
    let result = answer(shape, decision).map_err(|e| format!("{e:?}"))?;
    Ok(sent(Outbound::Answer {
        rpc_id: RequestId::Integer(0),
        result,
    })?)
}

fn plain_answers(shape: &AnswerShape) -> TestResult<Vec<Value>> {
    [
        Decision::Accept,
        Decision::AcceptForSession,
        Decision::Decline,
    ]
    .into_iter()
    .map(|decision| answered(shape, decision))
    .collect::<TestResult<Vec<Value>>>()
}

#[test]
fn command_and_file_change_decisions() -> TestResult<()> {
    let expected = ["accept", "acceptForSession", "decline"]
        .into_iter()
        .map(|wire| {
            json(&format!(
                r#"{{"id": 0, "result": {{"decision": "{wire}"}}}}"#
            ))
        })
        .collect::<serde_json::Result<Vec<Value>>>()?;
    assert_eq!(plain_answers(&AnswerShape::Command)?, expected);
    assert_eq!(plain_answers(&AnswerShape::FileChange)?, expected);
    Ok(())
}

#[test]
fn permissions_grant_back_what_was_requested() -> TestResult<()> {
    let shape =
        AnswerShape::Permissions(json(r#"{"network": {"enabled": true}}"#)?);
    assert_eq!(
        answered(&shape, Decision::Accept)?,
        json(
            r#"{"id": 0, "result": {"permissions": {"network": {"enabled": true}}, "scope": "turn"}}"#
        )?
    );
    assert_eq!(
        answered(&shape, Decision::AcceptForSession)?,
        json(
            r#"{"id": 0, "result": {"permissions": {"network": {"enabled": true}}, "scope": "session"}}"#
        )?
    );
    assert_eq!(
        answered(&shape, Decision::Decline)?,
        json(r#"{"id": 0, "result": {"permissions": {}}}"#)?
    );
    Ok(())
}

const USER_INPUT: &str = r#"{"method": "item/tool/requestUserInput", "id": 0, "params": {"threadId": "th_1", "turnId": "tu_1", "itemId": "call_1", "questions": [{"id": "preferred_color", "header": "Color", "question": "Which color do you prefer?", "isOther": true, "isSecret": false, "options": [{"label": "Red", "description": "Choose Red."}, {"label": "Blue", "description": "Choose Blue."}]}], "isBlocking": false, "autoResolutionMs": null}}"#;

#[test]
fn question_keys_are_distinct_even_when_display_text_repeats() -> TestResult<()>
{
    let mut request = json(USER_INPUT)?;
    let questions = request
        .pointer_mut("/params/questions")
        .and_then(Value::as_array_mut)
        .ok_or("missing questions")?;
    let first = questions.first().ok_or("missing first question")?.clone();
    questions.push(first.clone());
    assert!(matches!(
        parse_line(&request.to_string())?,
        Inbound::Unsupported {
            rpc_id: RequestId::Integer(0),
            ..
        }
    ));

    let questions = request
        .pointer_mut("/params/questions")
        .and_then(Value::as_array_mut)
        .ok_or("missing questions")?;
    let _ = questions.pop();
    let mut second = first;
    *second.get_mut("id").ok_or("missing question ID")? =
        Value::String(String::from("alternate_color"));
    questions.push(second);
    let Inbound::Approval { shape, .. } = parse_line(&request.to_string())?
    else {
        return Err("expected two answerable questions".into());
    };
    let red = Answer(Vec::from([String::from("Red")]));
    let blue = Answer(Vec::from([String::from("Blue")]));
    assert!(matches!(
        answer(&shape, Decision::Answer(Vec::from([red.clone()]))),
        Err(AnswerError::NotApplicable)
    ));
    assert!(matches!(
        answer(
            &shape,
            Decision::Answer(Vec::from([
                red.clone(),
                blue.clone(),
                red.clone()
            ]))
        ),
        Err(AnswerError::NotApplicable)
    ));
    assert_eq!(
        answered(&shape, Decision::Answer(Vec::from([red, blue])))?,
        json(
            r#"{"id":0,"result":{"answers":{"preferred_color":{"answers":["Red"]},"alternate_color":{"answers":["Blue"]}}}}"#
        )?
    );
    Ok(())
}

#[test]
fn a_secret_question_is_declined_without_its_content()
-> Result<(), Box<dyn std::error::Error>> {
    let line =
        USER_INPUT.replace(r#""isSecret": false"#, r#""isSecret": true"#);
    assert_eq!(
        parse_line(&line)?,
        Inbound::Declined {
            rpc_id: RequestId::Integer(0),
            event: CodexEvent::Thread {
                thread: ThreadId(String::from("th_1")),
                event: ThreadEvent::SecretQuestionDeclined {
                    turn: TurnId(String::from("tu_1")),
                },
            },
        }
    );
    Ok(())
}

#[test]
fn user_input_is_a_question_answered_by_question_id()
-> Result<(), Box<dyn std::error::Error>> {
    let (shape, event) = match parse_line(USER_INPUT)? {
        Inbound::Approval { shape, event, .. } => Some((shape, event)),
        Inbound::Event(_)
        | Inbound::Response { .. }
        | Inbound::Resolved { .. }
        | Inbound::Unsupported { .. }
        | Inbound::Declined { .. } => None,
    }
    .ok_or("expected a value")?;
    assert_eq!(
        event,
        ThreadEvent::ApprovalRequested {
            id: ApprovalId(String::from("integer:0")),
            turn: TurnId(String::from("tu_1")),
            item: String::from("call_1"),
            kind: ApprovalKind::UserInput {
                questions: Vec::from([Question {
                    header: String::from("Color"),
                    text: String::from("Which color do you prefer?"),
                    options: Vec::from([
                        QuestionOption {
                            label: String::from("Red"),
                            description: String::from("Choose Red."),
                        },
                        QuestionOption {
                            label: String::from("Blue"),
                            description: String::from("Choose Blue."),
                        },
                    ]),
                    selection: Selection::One,
                }]),
            },
        }
    );
    assert_eq!(
        answered(
            &shape,
            Decision::Answer(Vec::from([Answer(Vec::from([String::from(
                "Blue"
            )]))]))
        )?,
        json(
            r#"{"id": 0, "result": {"answers": {"preferred_color": {"answers": ["Blue"]}}}}"#
        )?
    );
    assert_eq!(
        match answer(&shape, Decision::Accept) {
            Err(AnswerError::NotApplicable) => "not applicable",
            Err(AnswerError::Encode(_)) => "encode",
            Ok(_) => "answered",
        },
        "not applicable"
    );
    Ok(())
}

#[test]
fn an_answer_that_does_not_encode_is_an_encode_error() {
    assert_eq!(
        match encoded(BTreeMap::from([((1, 2), "a tuple is not a JSON key")])) {
            Err(AnswerError::Encode(e)) => e.to_string(),
            Err(AnswerError::NotApplicable) => String::from("not applicable"),
            Ok(value) => value.to_string(),
        },
        "key must be a string"
    );
}

#[test]
fn unsupported_request_is_rejected_with_method_not_found() -> TestResult<()> {
    assert_eq!(
        sent(Outbound::Reject {
            rpc_id: RequestId::Integer(4),
            message: String::from("conductor does not handle item/tool/call"),
        })?,
        json(
            r#"{"id": 4, "error": {"code": -32601,
            "message": "conductor does not handle item/tool/call"}}"#
        )?
    );
    Ok(())
}

#[test]
fn command_approval_accepts_extra_wire_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let line = r#"{"method":"item/commandExecution/requestApproval","id":0,"params":{"kind":"command","threadId":"th_1","turnId":"tu_1","itemId":"exec-1","startedAtMs":1,"reason":"May I?","command":"printf hi > a.txt","cwd":"/tmp/s","availableDecisions":["accept",{"acceptWithExecpolicyAmendment":{"execpolicy_amendment":["printf"]}},"cancel"]}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::Approval {
            rpc_id: RequestId::Integer(0),
            thread: ThreadId(String::from("th_1")),
            shape: AnswerShape::Command,
            event: ThreadEvent::ApprovalRequested {
                id: ApprovalId(String::from("integer:0")),
                turn: TurnId(String::from("tu_1")),
                item: String::from("exec-1"),
                kind: ApprovalKind::Command {
                    command: Some(String::from("printf hi > a.txt")),
                    cwd: Some(String::from("/tmp/s")),
                    reason: Some(String::from("May I?")),
                },
            },
        }
    );
    Ok(())
}

#[test]
fn a_permissions_request_lists_what_it_asks_for() -> TestResult<()> {
    let line = r#"{"method":"item/permissions/requestApproval","id":3,"params":{"threadId":"th_1","turnId":"tu_1","itemId":"exec-2","startedAtMs":1,"cwd":"/w","reason":"to fetch","permissions":{"unsupported":true,"network":{"enabled":true,"future":true},"fileSystem":{"write":["/home/u/.cargo"],"entries":[{"access":"write","path":{"type":"special","value":{"kind":"slashTmp"}}},{"access":"read","path":{"type":"path","path":"/etc/hosts"}}]}}}}"#;
    let inbound = parse_line(line)?;
    if let Inbound::Approval { shape, .. } = &inbound {
        let grant = answer(shape, Decision::Accept).ok();
        assert_eq!(
            grant,
            Some(json(
                r#"{"permissions":{"network":{"enabled":true},"fileSystem":{"write":["/home/u/.cargo"],"entries":[{"access":"write","path":{"type":"special","value":{"kind":"slashTmp"}}},{"access":"read","path":{"type":"path","path":"/etc/hosts"}}]}},"scope":"turn"}"#
            )?)
        );
    }
    assert_eq!(
        match inbound {
            Inbound::Approval {
                event:
                    ThreadEvent::ApprovalRequested {
                        kind: ApprovalKind::Permissions { reason, asks },
                        ..
                    },
                ..
            } => Some((reason, asks)),
            _ => None,
        },
        Some((
            Some(String::from("to fetch")),
            Vec::from([
                PermissionAsk::Network,
                PermissionAsk::Read(Vec::from([String::from("/etc/hosts")])),
                PermissionAsk::Write(Vec::from([
                    String::from("/home/u/.cargo"),
                    String::from("/tmp"),
                ])),
            ])
        ))
    );
    Ok(())
}

#[test]
fn unknown_notification_keeps_its_thread()
-> Result<(), Box<dyn std::error::Error>> {
    let line =
        r#"{"method":"thread/brandNew","params":{"threadId":"th_1","x":1}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::Event(CodexEvent::Thread {
            thread: ThreadId(String::from("th_1")),
            event: ThreadEvent::Unknown(json(line)?),
        })
    );
    Ok(())
}

#[test]
fn known_method_with_drifted_params_becomes_unknown()
-> Result<(), Box<dyn std::error::Error>> {
    let line = r#"{"method":"turn/completed","params":{"threadId":"th_1","turn":{"id":"tu_1","items":[],"status":"paused"}}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::Event(CodexEvent::Thread {
            thread: ThreadId(String::from("th_1")),
            event: ThreadEvent::Unknown(json(line)?),
        })
    );
    Ok(())
}

#[test]
fn unknown_server_request_still_yields_its_id()
-> Result<(), Box<dyn std::error::Error>> {
    let line =
        r#"{"method":"item/frobnicate","id":9,"params":{"threadId":"th_1"}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::Unsupported {
            rpc_id: RequestId::Integer(9),
            method: String::from("item/frobnicate"),
            event: CodexEvent::Thread {
                thread: ThreadId(String::from("th_1")),
                event: ThreadEvent::Unknown(json(line)?),
            },
        }
    );
    Ok(())
}

#[test]
fn resolved_names_the_request_id() -> Result<(), Box<dyn std::error::Error>> {
    let line = r#"{"method":"serverRequest/resolved","params":{"threadId":"th_1","requestId":0}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::Resolved {
            thread: ThreadId(String::from("th_1")),
            rpc_id: RequestId::Integer(0),
        }
    );
    Ok(())
}

#[test]
fn tool_notifications_emit_shared_phases_and_file_changes()
-> Result<(), Box<dyn std::error::Error>> {
    use agents::{
        Change, FileChange, ToolCallId, ToolKind, ToolOutcome, ToolPhase,
    };
    let cases = [
        (
            r#"{"method":"item/started","params":{"threadId":"th","turnId":"tu","item":{"type":"commandExecution","id":"call","command":"pwd","status":"inProgress"}}}"#,
            ToolPhase::Started {
                tool: ToolKind::Command {
                    command: String::from("pwd"),
                },
            },
        ),
        (
            r#"{"method":"item/started","params":{"threadId":"th","turnId":"tu","item":{"type":"fileChange","id":"call","changes":[{"path":"a","kind":{"type":"add"}},{"path":"b","kind":{"type":"update","move_path":"elsewhere"}},{"path":"c","kind":{"type":"delete"}}],"status":"inProgress"}}}"#,
            ToolPhase::Started {
                tool: ToolKind::FileChange {
                    files: Vec::from([
                        FileChange {
                            path: String::from("a"),
                            change: Change::Write,
                        },
                        FileChange {
                            path: String::from("b"),
                            change: Change::Edit,
                        },
                        FileChange {
                            path: String::from("c"),
                            change: Change::Delete,
                        },
                    ]),
                },
            },
        ),
        (
            r#"{"method":"item/completed","params":{"threadId":"th","turnId":"tu","item":{"type":"commandExecution","id":"call","command":"pwd","status":"completed"}}}"#,
            ToolPhase::Finished {
                outcome: ToolOutcome::Succeeded,
            },
        ),
        (
            r#"{"method":"item/completed","params":{"threadId":"th","turnId":"tu","item":{"type":"commandExecution","id":"call","command":"pwd","status":"declined"}}}"#,
            ToolPhase::Finished {
                outcome: ToolOutcome::Declined,
            },
        ),
        (
            r#"{"method":"item/completed","params":{"threadId":"th","turnId":"tu","item":{"type":"commandExecution","id":"call","command":"pwd","status":"failed"}}}"#,
            ToolPhase::Finished {
                outcome: ToolOutcome::Failed,
            },
        ),
        (
            r#"{"method":"item/completed","params":{"threadId":"th","turnId":"tu","item":{"type":"fileChange","id":"call","changes":[],"status":"new_status"}}}"#,
            ToolPhase::Finished {
                outcome: ToolOutcome::Failed,
            },
        ),
    ];
    let (got, want) = cases
        .into_iter()
        .map(|(line, phase)| {
            Ok((
                parse_line(line)?,
                Inbound::Event(CodexEvent::Thread {
                    thread: super::ThreadId(String::from("th")),
                    event: super::ThreadEvent::ToolCall {
                        turn: super::TurnId(String::from("tu")),
                        call: ToolCallId(String::from("call")),
                        phase,
                    },
                }),
            ))
        })
        .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?
        .into_iter()
        .unzip::<Inbound, Inbound, Vec<Inbound>, Vec<Inbound>>();
    assert_eq!(got, want);
    Ok(())
}

#[test]
fn completed_turns_emit_shared_outcomes_with_failure_messages()
-> Result<(), Box<dyn std::error::Error>> {
    use agents::TurnOutcome;
    let cases = [
        (
            r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"tu","status":"completed"}}}"#,
            TurnOutcome::Completed,
        ),
        (
            r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"tu","status":"interrupted"}}}"#,
            TurnOutcome::Interrupted,
        ),
        (
            r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"tu","status":"failed","error":{"message":"unavailable"}}}}"#,
            TurnOutcome::Failed {
                message: String::from("unavailable"),
            },
        ),
        (
            r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"tu","status":"failed"}}}"#,
            TurnOutcome::Failed {
                message: String::from("the turn failed"),
            },
        ),
        (
            r#"{"method":"turn/completed","params":{"threadId":"th","turn":{"id":"tu","status":"inProgress"}}}"#,
            TurnOutcome::Failed {
                message: String::from("the turn failed"),
            },
        ),
    ];
    let (got, want) = cases
        .into_iter()
        .map(|(line, outcome)| {
            Ok((
                parse_line(line)?,
                Inbound::Event(CodexEvent::Thread {
                    thread: super::ThreadId(String::from("th")),
                    event: super::ThreadEvent::TurnCompleted {
                        turn: super::TurnId(String::from("tu")),
                        outcome,
                    },
                }),
            ))
        })
        .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?
        .into_iter()
        .unzip::<Inbound, Inbound, Vec<Inbound>, Vec<Inbound>>();
    assert_eq!(got, want);
    Ok(())
}
#[test]
fn hidden_models_are_left_out_and_the_default_is_marked() -> TestResult<()> {
    let listed = serde_json::from_str::<Value>(
        r#"{"data": [
            {"id": "gpt-6", "displayName": "GPT-6", "description": "a", "isDefault": false, "supportedReasoningEfforts": []},
            {"id": "gpt-6-luna", "displayName": "Luna", "description": "b", "isDefault": true, "supportedReasoningEfforts": [{"reasoningEffort": "high"}]},
            {"id": "gpt-5", "displayName": "GPT-5", "description": "c", "hidden": true, "supportedReasoningEfforts": []}
        ]}"#,
    )?;
    let models = super::models(listed)?;
    assert_eq!(
        models
            .choices
            .iter()
            .map(|choice| (choice.id.0.as_str(), choice.efforts.clone()))
            .collect::<Vec<_>>(),
        Vec::from([
            ("gpt-6", BTreeSet::new()),
            ("gpt-6-luna", BTreeSet::from([Effort::High]))
        ])
    );
    assert_eq!(
        models.default,
        Some(agents::ModelId(String::from("gpt-6-luna")))
    );
    Ok(())
}

#[test]
fn the_user_agent_is_read_from_initialize() -> TestResult<()> {
    let result = serde_json::from_str::<Value>(
        r#"{"userAgent": "conductor/0.166.0 (Ubuntu 24.4.0; x86_64)"}"#,
    )?;
    assert_eq!(
        super::user_agent(result)?,
        "conductor/0.166.0 (Ubuntu 24.4.0; x86_64)"
    );
    Ok(())
}
