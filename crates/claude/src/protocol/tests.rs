use alloc::collections::BTreeSet;

use serde_json::Value;

use agents::{
    Answer, Change, Effort, FileChange, ModelId, Question, QuestionOption,
    Selection, SubagentOutcome, ToolKind, ToolOutcome, TurnOutcome,
};

use super::{
    Block, ClaudeEvent, ControlCall, Inbound, Open, Outbound,
    PermissionDecision, PermissionMode, PermissionRequestId, Role, encode,
    parse_line,
};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

fn json(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(text)
}

fn sent(msg: Outbound) -> serde_json::Result<Value> {
    json(&encode(msg)?)
}

fn asked(line: &str) -> TestResult<(ClaudeEvent, Open)> {
    match parse_line(line)? {
        Inbound::Permission { open, event, .. } => Ok((event, open)),
        other @ (Inbound::Event(_)
        | Inbound::ControlResponse { .. }
        | Inbound::UnsupportedControlRequest { .. }) => {
            Err(format!("not a permission request: {other:?}").into())
        }
    }
}

fn answered(
    line: &str,
    decision: PermissionDecision,
) -> TestResult<(ClaudeEvent, Value)> {
    let (event, open) = asked(line)?;
    let reply = sent(Outbound::Permission {
        id: PermissionRequestId(String::from("r1")),
        decision,
        open,
    })?;
    let response = reply
        .get("response")
        .and_then(|envelope| envelope.get("response"))
        .cloned()
        .ok_or("the reply has no response")?;
    Ok((event, response))
}

const BASH: &str = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","display_name":"Bash","input":{"command":"touch t1.txt","description":"Create empty file t1.txt"},"description":"Create empty file t1.txt","permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"touch t1.txt"}],"behavior":"allow","destination":"localSettings"},{"type":"addDirectories","directories":["/tmp/s1-scratch"],"destination":"session"},{"type":"setMode","mode":"acceptEdits","destination":"session"}],"blocked_path":"/tmp/s1-scratch/t1.txt","tool_use_id":"toolu_1"}}"#;

const WRITE: &str = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Write","display_name":"Write","input":{"file_path":"/tmp/a.txt","content":"hi"},"description":"a.txt","permission_suggestions":[{"type":"setMode","mode":"acceptEdits","destination":"session"}],"tool_use_id":"toolu_2"}}"#;

#[test]
fn task_and_nested_frames_read_as_sub_agents() -> TestResult<()> {
    let events = [
        r#"{"type":"system","subtype":"task_started","task_id":"b1","tool_use_id":"toolu_1","description":"sleep","task_type":"local_bash","session_id":"s"}"#,
        r#"{"type":"system","subtype":"task_notification","task_id":"a1","tool_use_id":"toolu_2","status":"failed","output_file":"","summary":"","session_id":"s"}"#,
        r#"{"type":"system","subtype":"task_notification","task_id":"a2","status":"stopped","output_file":"","summary":"cut short","session_id":"s"}"#,
        r#"{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"hi"}},"parent_tool_use_id":"toolu_2","session_id":"s"}"#,
        r#"{"type":"assistant","parent_tool_use_id":"toolu_2","agent_id":"a1","uuid":"u","message":{"content":[{"type":"text","text":"hi"}]},"session_id":"s"}"#,
    ]
    .into_iter()
    .map(|line| match parse_line(line)? {
        Inbound::Event(ClaudeEvent::Unknown(_)) => Ok(None),
        Inbound::Event(event) => Ok(Some(event)),
        other => Err(format!("not an event: {other:?}").into()),
    })
    .collect::<TestResult<Vec<Option<ClaudeEvent>>>>()?;
    assert_eq!(
        events,
        Vec::from([
            None,
            Some(ClaudeEvent::SubagentEnded {
                agent: String::from("a1"),
                outcome: SubagentOutcome::Failed,
                summary: None,
            }),
            Some(ClaudeEvent::SubagentEnded {
                agent: String::from("a2"),
                outcome: SubagentOutcome::Stopped,
                summary: Some(String::from("cut short")),
            }),
            None,
            Some(ClaudeEvent::SubagentMessage {
                agent: String::from("a1"),
                role: Role::Assistant,
                content: Vec::from([Block::Text(String::from("hi"))]),
            }),
        ])
    );
    Ok(())
}

const ASK: &str = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","display_name":"AskUserQuestion","input":{"questions":[{"question":"Which fruits do you like?","header":"Fruits","options":[{"label":"Apple","description":"Crisp"},{"label":"Pear","description":"Soft"}],"multiSelect":true},{"question":"Which color do you prefer?","header":"Color","options":[{"label":"Red","description":"Warm"},{"label":"Blue","description":"Cool"}],"multiSelect":false}]},"tool_use_id":"toolu_3","requires_user_interaction":true}}"#;

#[test]
fn repeated_question_text_is_refused_and_wrong_counts_fail() -> TestResult<()> {
    let line =
        ASK.replace("Which color do you prefer?", "Which fruits do you like?");
    assert!(matches!(
        parse_line(&line)?,
        Inbound::UnsupportedControlRequest { request_id, .. } if request_id == "r1"
    ));

    let (_, open) = asked(ASK)?;
    let reply = |answers| Outbound::Permission {
        id: PermissionRequestId(String::from("r1")),
        decision: PermissionDecision::Answer(answers),
        open: open.clone(),
    };
    let answer = Answer(Vec::from([String::from("Pear")]));
    assert!(sent(reply(Vec::from([answer.clone()]))).is_err());
    assert!(
        sent(reply(Vec::from([
            answer.clone(),
            answer.clone(),
            answer.clone()
        ])))
        .is_err()
    );
    assert!(sent(reply(Vec::from([answer.clone(), answer]))).is_ok());
    Ok(())
}

#[test]
fn allow_echoes_the_proposed_input_as_updated_input() -> TestResult<()> {
    assert_eq!(
        answered(WRITE, PermissionDecision::Allow)?.1,
        json(
            r#"{"behavior": "allow", "updatedInput": {"file_path": "/tmp/a.txt", "content": "hi"}}"#
        )?
    );
    Ok(())
}

#[test]
fn allow_for_session_adds_the_suggested_rules_for_the_session_only()
-> TestResult<()> {
    let (event, response) =
        answered(BASH, PermissionDecision::AllowForSession)?;
    assert_eq!(
        event,
        ClaudeEvent::PermissionRequested {
            agent: None,
            id: PermissionRequestId(String::from("r1")),
            tool_name: String::from("Bash"),
            tool: ToolKind::Command {
                command: String::from("touch t1.txt")
            },
            tool_use_id: String::from("toolu_1"),
            for_session: Some(String::from("Bash(touch t1.txt)")),
        }
    );
    assert_eq!(
        response,
        json(
            r#"{"behavior": "allow",
            "updatedInput": {"command": "touch t1.txt", "description": "Create empty file t1.txt"},
            "updatedPermissions": [{"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "touch t1.txt"}],
                "behavior": "allow", "destination": "session"}]}"#
        )?
    );
    Ok(())
}

#[test]
fn a_mixed_rule_list_offers_no_session_grant() -> TestResult<()> {
    let mut frame = json(BASH)?;
    frame["request"]["permission_suggestions"][0]["rules"] = json(
        r#"[{"toolName":"Bash","ruleContent":"touch t1.txt"},{"toolName":"Bash","scope":{"future":"wildcard"}}]"#,
    )?;
    let (event, response) =
        answered(&frame.to_string(), PermissionDecision::AllowForSession)?;
    assert!(matches!(
        event,
        ClaudeEvent::PermissionRequested {
            for_session: None,
            ..
        }
    ));
    assert_eq!(response.get("updatedPermissions"), Some(&json("[]")?));
    Ok(())
}

#[test]
fn a_suggested_mode_is_no_session_grant() -> TestResult<()> {
    let (event, response) =
        answered(WRITE, PermissionDecision::AllowForSession)?;
    assert_eq!(
        (event, response.get("updatedPermissions")),
        (
            ClaudeEvent::PermissionRequested {
                agent: None,
                id: PermissionRequestId(String::from("r1")),
                tool_name: String::from("Write"),
                tool: ToolKind::FileChange {
                    files: Vec::from([FileChange {
                        path: String::from("/tmp/a.txt"),
                        change: Change::Write
                    }])
                },
                tool_use_id: String::from("toolu_2"),
                for_session: None,
            },
            Some(&json("[]")?),
        )
    );
    Ok(())
}

fn option(label: &str, description: &str) -> QuestionOption {
    QuestionOption {
        label: String::from(label),
        description: String::from(description),
    }
}

#[test]
fn ask_user_question_is_a_question_answered_in_its_input() -> TestResult<()> {
    let (event, response) = answered(
        ASK,
        PermissionDecision::Answer(Vec::from([
            Answer(Vec::from([String::from("Apple"), String::from("Pear")])),
            Answer(Vec::from([String::from("Green, really")])),
        ])),
    )?;
    assert_eq!(
        event,
        ClaudeEvent::QuestionAsked {
            agent: None,
            id: PermissionRequestId(String::from("r1")),
            questions: Vec::from([
                Question {
                    header: String::from("Fruits"),
                    text: String::from("Which fruits do you like?"),
                    options: Vec::from([
                        option("Apple", "Crisp"),
                        option("Pear", "Soft")
                    ]),
                    selection: Selection::Many,
                },
                Question {
                    header: String::from("Color"),
                    text: String::from("Which color do you prefer?"),
                    options: Vec::from([
                        option("Red", "Warm"),
                        option("Blue", "Cool")
                    ]),
                    selection: Selection::One,
                },
            ]),
            tool_use_id: String::from("toolu_3"),
        }
    );
    assert_eq!(
        (
            response.get("behavior"),
            response
                .get("updatedInput")
                .and_then(|input| input.get("answers"))
        ),
        (
            Some(&json(r#""allow""#)?),
            Some(&json(
                r#"{"Which fruits do you like?": "Apple, Pear", "Which color do you prefer?": "Green, really"}"#
            )?)
        )
    );
    Ok(())
}

fn denied() -> TestResult<Value> {
    let (_, open) = asked(WRITE)?;
    Ok(sent(Outbound::Permission {
        id: PermissionRequestId(String::from("r2")),
        decision: PermissionDecision::Deny {
            message: String::from("not b.txt"),
        },
        open,
    })?)
}

#[test]
fn denial_sends_the_reason() -> TestResult<()> {
    assert_eq!(
        denied()?,
        json(
            r#"{"type": "control_response", "response": {"subtype": "success", "request_id": "r2",
            "response": {"behavior": "deny", "message": "not b.txt"}}}"#
        )?
    );
    Ok(())
}

fn control(call: ControlCall) -> serde_json::Result<Value> {
    sent(Outbound::Control {
        request_id: String::from("req_7"),
        call,
    })
}

#[test]
fn control_requests_match_the_sdk_envelope() -> TestResult<()> {
    assert_eq!(
        control(ControlCall::Interrupt)?,
        json(
            r#"{"type": "control_request", "request_id": "req_7", "request": {"subtype": "interrupt"}}"#
        )?
    );
    assert_eq!(
        control(ControlCall::SetPermissionMode(PermissionMode::AcceptEdits))?,
        json(
            r#"{"type": "control_request", "request_id": "req_7",
            "request": {"subtype": "set_permission_mode", "mode": "acceptEdits"}}"#
        )?
    );
    assert_eq!(
        control(ControlCall::Initialize)?,
        json(
            r#"{"type": "control_request", "request_id": "req_7", "request": {"subtype": "initialize"}}"#
        )?
    );
    Ok(())
}

#[test]
fn user_text_is_sent_as_one_text_block() -> TestResult<()> {
    assert_eq!(
        sent(Outbound::User(String::from("create a.txt")))?,
        json(
            r#"{"type": "user", "message": {"role": "user",
            "content": [{"type": "text", "text": "create a.txt"}]}}"#
        )?
    );
    Ok(())
}

#[test]
fn unsupported_control_request_gets_an_error_reply() -> TestResult<()> {
    assert_eq!(
        sent(Outbound::ControlError {
            request_id: String::from("cli_9"),
            message: String::from(
                "unsupported control request subtype: hook_callback"
            ),
        })?,
        json(
            r#"{"type": "control_response", "response": {"subtype": "error", "request_id": "cli_9",
            "error": "unsupported control request subtype: hook_callback"}}"#
        )?
    );
    Ok(())
}

#[test]
fn unknown_type_becomes_unknown_event_with_the_raw_json()
-> Result<(), Box<dyn std::error::Error>> {
    let line = r#"{"type":"brand_new_frame","x":1}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::Event(ClaudeEvent::Unknown(json(
            r#"{"type": "brand_new_frame", "x": 1}"#
        )?))
    );
    Ok(())
}

#[test]
fn unknown_control_subtype_still_yields_its_request_id()
-> Result<(), Box<dyn std::error::Error>> {
    let line = r#"{"type":"control_request","request_id":"cli_3","request":{"subtype":"elicit_frobnicate","q":1}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::UnsupportedControlRequest {
            request_id: String::from("cli_3"),
            subtype: String::from("elicit_frobnicate")
        }
    );
    Ok(())
}

#[test]
fn malformed_can_use_tool_is_still_answered()
-> Result<(), Box<dyn std::error::Error>> {
    let line = r#"{"type":"control_request","request_id":"cli_5","request":{"subtype":"can_use_tool"}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::UnsupportedControlRequest {
            request_id: String::from("cli_5"),
            subtype: String::from("can_use_tool")
        }
    );
    Ok(())
}

#[test]
fn can_use_tool_without_its_tool_use_id_is_refused()
-> Result<(), Box<dyn std::error::Error>> {
    let line = r#"{"type":"control_request","request_id":"cli_6","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"a.txt"}}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::UnsupportedControlRequest {
            request_id: String::from("cli_6"),
            subtype: String::from("can_use_tool without tool_use_id")
        }
    );
    Ok(())
}

#[test]
fn hook_callback_is_unsupported_not_unknown()
-> Result<(), Box<dyn std::error::Error>> {
    let line = r#"{"type":"control_request","request_id":"cli_4","request":{"subtype":"hook_callback","callback_id":"hook_0","input":{}}}"#;
    assert_eq!(
        parse_line(line)?,
        Inbound::UnsupportedControlRequest {
            request_id: String::from("cli_4"),
            subtype: String::from("hook_callback")
        }
    );
    Ok(())
}

struct ToolCase {
    name: String,
    input: &'static str,
    want: ToolKind,
}

fn other(name: &str, input: &'static str, detail: &str) -> ToolCase {
    ToolCase {
        name: String::from(name),
        input,
        want: ToolKind::Other {
            name: String::from(name),
            detail: String::from(detail),
        },
    }
}

fn tool_cases() -> [ToolCase; 12] {
    [
        other(
            "Agent",
            r#"{"description":"Review the diff","prompt":"..."}"#,
            "Review the diff",
        ),
        ToolCase {
            name: String::from("Bash"),
            input: r#"{"command":"ls -a"}"#,
            want: ToolKind::Command {
                command: String::from("ls -a"),
            },
        },
        ToolCase {
            name: String::from("Write"),
            input: r#"{"file_path":"a.txt"}"#,
            want: ToolKind::FileChange {
                files: Vec::from([FileChange {
                    path: String::from("a.txt"),
                    change: Change::Write,
                }]),
            },
        },
        ToolCase {
            name: String::from("Edit"),
            input: r#"{"file_path":"b.txt"}"#,
            want: ToolKind::FileChange {
                files: Vec::from([FileChange {
                    path: String::from("b.txt"),
                    change: Change::Edit,
                }]),
            },
        },
        ToolCase {
            name: String::from("MultiEdit"),
            input: r#"{"file_path":"c.txt"}"#,
            want: ToolKind::FileChange {
                files: Vec::from([FileChange {
                    path: String::from("c.txt"),
                    change: Change::Edit,
                }]),
            },
        },
        other("Read", r#"{"file_path":"d.txt"}"#, "d.txt"),
        other("Grep", r#"{"pattern":"fn main"}"#, "fn main"),
        other("Glob", r#"{"pattern":"*.rs"}"#, "*.rs"),
        other(
            "WebFetch",
            r#"{"url":"https://example.com"}"#,
            "https://example.com",
        ),
        other(
            "Write",
            r#"{"content":"no path"}"#,
            r#"{"content":"no path"}"#,
        ),
        other("Bash", r#"{"command":7}"#, r#"{"command":7}"#),
        other(
            "TodoWrite",
            r#"{"todos":[{"content":"a","status":"later"}]}"#,
            r#"{"todos":[{"content":"a","status":"later"}]}"#,
        ),
    ]
}

#[test]
fn tool_inputs_become_shared_tool_kinds()
-> Result<(), Box<dyn std::error::Error>> {
    let cases = tool_cases();
    let (got, want) = cases.into_iter().map(|case| {
        let line = format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"call","name":{},"input":{}}}]}}}}"#, serde_json::to_string(&case.name)?, json(case.input)?);
        let got = match parse_line(&line)? {
            Inbound::Event(ClaudeEvent::Message { content, .. }) => content.into_iter().find_map(|block| match block {
                super::Block::ToolUse { tool, .. } => Some(tool),
                super::Block::Text(_) | super::Block::Thinking(_) | super::Block::ToolResult { .. } | super::Block::Checklist(_) | super::Block::Other(_) => None,
            }),
            Inbound::Event(_) | Inbound::Permission { .. } | Inbound::ControlResponse { .. } | Inbound::UnsupportedControlRequest { .. } => None,
        };
        Ok((got, Some(case.want)))
    }).collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?.into_iter().unzip::<Option<ToolKind>, Option<ToolKind>, Vec<Option<ToolKind>>, Vec<Option<ToolKind>>>();
    assert_eq!(got, want);
    Ok(())
}

#[test]
fn turn_results_distinguish_errors_from_interrupts()
-> Result<(), Box<dyn std::error::Error>> {
    struct Case {
        is_error: String,
        reason: Option<String>,
        want: TurnOutcome,
    }
    let cases = [
        Case {
            is_error: String::from("null"),
            reason: None,
            want: TurnOutcome::Completed,
        },
        Case {
            is_error: String::from("false"),
            reason: Some(String::from("aborted_tools")),
            want: TurnOutcome::Completed,
        },
        Case {
            is_error: String::from("true"),
            reason: Some(String::from("aborted_tools")),
            want: TurnOutcome::Interrupted,
        },
        Case {
            is_error: String::from("true"),
            reason: Some(String::from("aborted_streaming")),
            want: TurnOutcome::Interrupted,
        },
        Case {
            is_error: String::from("true"),
            reason: None,
            want: TurnOutcome::Failed {
                message: String::from("error_during_execution"),
            },
        },
        Case {
            is_error: String::from("true"),
            reason: Some(String::from("new_reason")),
            want: TurnOutcome::Failed {
                message: String::from("error_during_execution"),
            },
        },
    ];
    let (got, want) = cases.into_iter().map(|case| {
        let line = format!(r#"{{"type":"result","subtype":"error_during_execution","session_id":"s","is_error":{},"terminal_reason":{}}}"#, case.is_error, serde_json::to_string(&case.reason)?);
        let got = match parse_line(&line)? {
            Inbound::Event(ClaudeEvent::TurnFinished { outcome, .. }) => Some(outcome),
            Inbound::Event(_) | Inbound::Permission { .. } | Inbound::ControlResponse { .. } | Inbound::UnsupportedControlRequest { .. } => None,
        };
        Ok((got, Some(case.want)))
    }).collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?.into_iter().unzip::<Option<TurnOutcome>, Option<TurnOutcome>, Vec<Option<TurnOutcome>>, Vec<Option<TurnOutcome>>>();
    assert_eq!(got, want);
    Ok(())
}

#[test]
fn tool_results_use_the_shared_outcome_and_default_to_success()
-> Result<(), Box<dyn std::error::Error>> {
    let cases = [
        ("", ToolOutcome::Succeeded),
        (r#","is_error":null"#, ToolOutcome::Succeeded),
        (r#","is_error":false"#, ToolOutcome::Succeeded),
        (r#","is_error":true"#, ToolOutcome::Failed),
    ];
    let (got, want) = cases.into_iter().map(|(field, want)| {
        let line = format!(r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"call"{field}}}]}}}}"#);
        let got = match parse_line(&line)? {
            Inbound::Event(ClaudeEvent::Message { content, .. }) => content.into_iter().find_map(|block| match block {
                super::Block::ToolResult { outcome, .. } => Some(outcome),
                super::Block::Text(_) | super::Block::Thinking(_) | super::Block::ToolUse { .. } | super::Block::Checklist(_) | super::Block::Other(_) => None,
            }),
            Inbound::Event(_) | Inbound::Permission { .. } | Inbound::ControlResponse { .. } | Inbound::UnsupportedControlRequest { .. } => None,
        };
        Ok((got, Some(want)))
    }).collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?.into_iter().unzip::<Option<ToolOutcome>, Option<ToolOutcome>, Vec<Option<ToolOutcome>>, Vec<Option<ToolOutcome>>>();
    assert_eq!(got, want);
    Ok(())
}
#[test]
fn the_default_row_names_the_model_with_its_resolved_model() -> TestResult<()> {
    let listed = serde_json::from_str::<Value>(
        r#"{"models": [
            {"value": "default", "resolvedModel": "haiku-x", "displayName": "Default", "description": "d"},
            {"value": "opus", "resolvedModel": "opus-x", "displayName": "Opus", "description": "o", "supportedEffortLevels": ["low", "high"]},
            {"value": "haiku", "resolvedModel": "haiku-x", "displayName": "Haiku", "description": "h"},
            {"value": "custom", "displayName": "Custom", "description": "c"}
        ]}"#,
    )?;
    let models = super::models(&listed);
    assert_eq!(
        models
            .choices
            .iter()
            .map(|choice| (choice.id.0.as_str(), choice.efforts.clone()))
            .collect::<Vec<_>>(),
        Vec::from([
            ("opus", BTreeSet::from([Effort::Low, Effort::High])),
            ("haiku", BTreeSet::new()),
            ("custom", BTreeSet::new()),
        ])
    );
    assert_eq!(models.default, Some(ModelId(String::from("haiku"))));
    let undefaulted = serde_json::from_str::<Value>(
        r#"{"models": [{"value": "custom", "displayName": "Custom", "description": "c"}]}"#,
    )?;
    assert_eq!(
        super::models(&undefaulted).default,
        None,
        "without a default row no model is the default"
    );
    Ok(())
}
