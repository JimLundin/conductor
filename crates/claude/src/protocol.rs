use alloc::collections::BTreeSet;

use agents::Exit;
use agents::{
    Answer, Change, ChecklistEntry, ChecklistStatus, Effort, FileChange,
    ModelChoice, ModelId, Models, Question, QuestionOption, Selection,
    SubagentOutcome, ToolKind, ToolOutcome, TurnOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PermissionRequestId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionMode {
    Default,
    AcceptEdits,
}

impl PermissionMode {
    #[must_use]
    pub const fn wire(&self) -> &str {
        match self {
            Self::Default => "default",
            Self::AcceptEdits => "acceptEdits",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    AllowForSession,
    Answer(Vec<Answer>),
    Deny { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Assistant,
    User,
}

fn tool_kind(name: &str, input: &Value) -> ToolKind {
    let shown =
        match name {
            "Bash" => field(input, "command")
                .map(|command| ToolKind::Command { command }),
            "Write" => field(input, "file_path")
                .map(|path| one_file(path, Change::Write)),
            "Edit" | "MultiEdit" => field(input, "file_path")
                .map(|path| one_file(path, Change::Edit)),
            "Read" => {
                field(input, "file_path").map(|detail| other_tool(name, detail))
            }
            "Grep" | "Glob" => {
                field(input, "pattern").map(|detail| other_tool(name, detail))
            }
            "WebFetch" => {
                field(input, "url").map(|detail| other_tool(name, detail))
            }
            "Agent" | "Task" => field(input, "description")
                .map(|detail| other_tool(name, detail)),
            _ => None,
        };
    shown.unwrap_or_else(|| other_tool(name, input.to_string()))
}

fn one_file(path: String, change: Change) -> ToolKind {
    ToolKind::FileChange {
        files: Vec::from([FileChange { path, change }]),
    }
}

fn other_tool(name: &str, detail: String) -> ToolKind {
    ToolKind::Other {
        name: String::from(name),
        detail,
    }
}

fn field(input: &Value, name: &str) -> Option<String> {
    input.get(name).and_then(Value::as_str).map(str::to_owned)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Text(String),
    Thinking(String),
    ToolUse {
        id: String,
        name: String,
        tool: ToolKind,
    },
    ToolResult {
        tool_use_id: String,
        content: Value,
        outcome: ToolOutcome,
    },
    Checklist(Vec<ChecklistEntry>),
    Other(Value),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaudeEvent {
    TurnStarted {
        session_id: SessionId,
    },
    Message {
        role: Role,
        content: Vec<Block>,
    },
    StreamDelta {
        text: String,
    },
    ThinkingDelta {
        text: String,
    },
    PermissionRequested {
        agent: Option<String>,
        id: PermissionRequestId,
        tool_name: String,
        tool: ToolKind,
        tool_use_id: String,
        for_session: Option<String>,
    },
    QuestionAsked {
        agent: Option<String>,
        id: PermissionRequestId,
        questions: Vec<Question>,
        tool_use_id: String,
    },
    PermissionCancelled {
        id: PermissionRequestId,
    },
    TurnFinished {
        subtype: String,
        outcome: TurnOutcome,
        terminal_reason: Option<String>,
        session_id: SessionId,
        errors: Vec<String>,
    },
    SubagentStarted {
        agent: String,
        tool_use_id: String,
        description: String,
        kind: Option<String>,
    },
    SubagentMessage {
        agent: String,
        role: Role,
        content: Vec<Block>,
    },
    UnidentifiedSubagentMessage {
        parent: String,
        role: Role,
        content: Vec<Block>,
    },
    SubagentEnded {
        agent: String,
        outcome: SubagentOutcome,
        summary: Option<String>,
    },
    Exited {
        status: Exit,
    },
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Inbound {
    Event(ClaudeEvent),
    Permission {
        id: PermissionRequestId,
        open: Open,
        parent_tool_use_id: Option<String>,
        event: ClaudeEvent,
    },
    ControlResponse {
        request_id: String,
        outcome: Result<Value, String>,
    },
    UnsupportedControlRequest {
        request_id: String,
        subtype: String,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Frame {
    System(System),
    Assistant(Entry),
    User(Entry),
    StreamEvent {
        event: StreamEvent,
        parent_tool_use_id: Option<String>,
    },
    Result {
        subtype: String,
        is_error: Option<bool>,
        terminal_reason: Option<String>,
        session_id: String,
        errors: Option<Vec<String>>,
    },
    ControlRequest {
        request_id: String,
        request: Value,
        parent_tool_use_id: Option<String>,
    },
    ControlResponse {
        response: ControlResponse,
    },
    ControlCancelRequest {
        request_id: String,
    },
}

#[derive(Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
enum System {
    Init {
        session_id: String,
    },
    TaskStarted {
        task_id: String,
        tool_use_id: Option<String>,
        description: String,
        task_type: Option<String>,
        subagent_type: Option<String>,
    },
    TaskNotification {
        task_id: String,
        status: TaskEnd,
        summary: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum TaskEnd {
    Completed,
    Failed,
    Stopped,
}

const LOCAL_AGENT: &str = "local_agent";

#[derive(Deserialize)]
struct Entry {
    message: Message,
    parent_tool_use_id: Option<String>,
    agent_id: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Vec<Value>,
}

#[derive(Deserialize)]
struct StreamEvent {
    delta: Option<Delta>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Delta {
    TextDelta { text: String },
    ThinkingDelta { thinking: String },
}

#[derive(Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
enum ControlRequest {
    CanUseTool {
        tool_name: String,
        input: Value,
        tool_use_id: Option<String>,
        permission_suggestions: Option<Value>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Open {
    input: Value,
    grant: Option<Grant>,
}

#[derive(Debug, Clone, PartialEq)]
struct Grant {
    label: String,
    update: Update,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Suggestion {
    AddRules {
        #[serde(default)]
        rules: Value,
        behavior: Behavior,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Behavior {
    Allow,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rule {
    tool_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    rule_content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Update {
    AddRules {
        rules: Vec<Rule>,
        behavior: String,
        destination: String,
    },
}

#[derive(Deserialize)]
struct AskInput {
    questions: Vec<Asked>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asked {
    question: String,
    header: String,
    options: Vec<QuestionOption>,
    multi_select: Option<bool>,
}

pub const ASK_USER_QUESTION: &str = "AskUserQuestion";

const TODO_WRITE: &str = "TodoWrite";

#[derive(Deserialize)]
struct TodoInput {
    todos: Vec<Todo>,
}

#[derive(Deserialize)]
struct Todo {
    content: String,
    status: TodoStatus,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum TodoStatus {
    Pending,
    InProgress,
    Completed,
}

fn todos(input: &Value) -> serde_json::Result<Vec<ChecklistEntry>> {
    serde_json::from_value::<TodoInput>(input.clone()).map(|parsed| {
        parsed
            .todos
            .into_iter()
            .map(|todo| ChecklistEntry {
                text: todo.content,
                status: match todo.status {
                    TodoStatus::Pending => ChecklistStatus::Pending,
                    TodoStatus::InProgress => ChecklistStatus::InProgress,
                    TodoStatus::Completed => ChecklistStatus::Completed,
                },
            })
            .collect()
    })
}

impl Rule {
    fn label(&self) -> String {
        self.rule_content.as_ref().map_or_else(
            || self.tool_name.clone(),
            |content| format!("{}({content})", self.tool_name),
        )
    }
}

fn grant(raw: Option<Value>) -> Option<Grant> {
    let suggestions = serde_json::from_value::<Vec<Value>>(raw?).ok()?;
    let mut rules = Vec::new();
    for suggestion in suggestions {
        if let Ok(Suggestion::AddRules {
            rules: proposed,
            behavior: Behavior::Allow,
        }) = serde_json::from_value(suggestion)
        {
            rules.extend(serde_json::from_value::<Vec<Rule>>(proposed).ok()?);
        }
    }
    if rules.is_empty()
        || rules.iter().any(|rule| rule.tool_name.trim().is_empty())
    {
        return None;
    }
    Some(Grant {
        label: rules
            .iter()
            .map(Rule::label)
            .collect::<Vec<String>>()
            .join(", "),
        update: Update::AddRules {
            rules,
            behavior: String::from("allow"),
            destination: String::from("session"),
        },
    })
}

fn questions(input: &Value) -> serde_json::Result<Vec<Asked>> {
    let asked = serde_json::from_value::<AskInput>(input.clone())?.questions;
    let keys = asked
        .iter()
        .map(|one| &one.question)
        .collect::<BTreeSet<&String>>();
    if keys.len() != asked.len() {
        return Err(serde::de::Error::custom("duplicate question text"));
    }
    Ok(asked)
}

#[derive(Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
enum ControlResponse {
    Success {
        request_id: String,
        response: Option<Value>,
    },
    Error {
        request_id: String,
        error: String,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ContentBlock {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        content: Option<Value>,
        is_error: Option<bool>,
    },
}

pub fn parse_line(line: &str) -> serde_json::Result<Inbound> {
    let raw = serde_json::from_str::<Value>(line)?;
    Ok(match serde_json::from_value::<Frame>(raw.clone()) {
        Ok(frame) => inbound(frame, raw),
        Err(_) => Inbound::Event(ClaudeEvent::Unknown(raw)),
    })
}

fn inbound(frame: Frame, raw: Value) -> Inbound {
    match frame {
        Frame::System(system) => Inbound::Event(system_event(system, raw)),
        Frame::Assistant(entry) => entry_event(Role::Assistant, entry),
        Frame::User(entry) => entry_event(Role::User, entry),
        Frame::StreamEvent {
            event: StreamEvent { delta: None },
            ..
        }
        | Frame::StreamEvent {
            parent_tool_use_id: Some(_),
            ..
        } => Inbound::Event(ClaudeEvent::Unknown(raw)),
        Frame::StreamEvent {
            event:
                StreamEvent {
                    delta: Some(Delta::TextDelta { text }),
                },
            parent_tool_use_id: None,
        } => Inbound::Event(ClaudeEvent::StreamDelta { text }),
        Frame::StreamEvent {
            event:
                StreamEvent {
                    delta: Some(Delta::ThinkingDelta { thinking }),
                },
            parent_tool_use_id: None,
        } => Inbound::Event(ClaudeEvent::ThinkingDelta { text: thinking }),
        Frame::Result {
            subtype,
            is_error,
            terminal_reason,
            session_id,
            errors,
        } => Inbound::Event(ClaudeEvent::TurnFinished {
            outcome: match is_error
                .unwrap_or(false)
                .then_some(terminal_reason.as_deref())
            {
                None => TurnOutcome::Completed,
                Some(Some("aborted_streaming" | "aborted_tools")) => {
                    TurnOutcome::Interrupted
                }
                Some(_) => TurnOutcome::Failed {
                    message: subtype.clone(),
                },
            },
            subtype,
            terminal_reason,
            session_id: SessionId(session_id),
            errors: errors.unwrap_or_default(),
        }),
        Frame::ControlRequest {
            request_id,
            request,
            parent_tool_use_id,
        } => control_request(request_id, &request, parent_tool_use_id),
        Frame::ControlResponse {
            response:
                ControlResponse::Success {
                    request_id,
                    response,
                },
        } => Inbound::ControlResponse {
            request_id,
            outcome: Ok(response.unwrap_or(Value::Null)),
        },
        Frame::ControlResponse {
            response: ControlResponse::Error { request_id, error },
        } => Inbound::ControlResponse {
            request_id,
            outcome: Err(error),
        },
        Frame::ControlCancelRequest { request_id } => {
            Inbound::Event(ClaudeEvent::PermissionCancelled {
                id: PermissionRequestId(request_id),
            })
        }
    }
}

fn tool_outcome(is_error: Option<bool>) -> ToolOutcome {
    if is_error.unwrap_or(false) {
        ToolOutcome::Failed
    } else {
        ToolOutcome::Succeeded
    }
}

fn control_request(
    request_id: String,
    request: &Value,
    parent_tool_use_id: Option<String>,
) -> Inbound {
    match serde_json::from_value::<ControlRequest>(request.clone()) {
        Ok(ControlRequest::CanUseTool {
            tool_name,
            input,
            tool_use_id: Some(tool_use_id),
            permission_suggestions,
        }) => {
            let id = PermissionRequestId(request_id);
            let (event, grant) = if tool_name == ASK_USER_QUESTION {
                let Ok(asked) = questions(&input) else {
                    return Inbound::UnsupportedControlRequest {
                        request_id: id.0,
                        subtype: String::from("invalid AskUserQuestion"),
                    };
                };
                (
                    ClaudeEvent::QuestionAsked {
                        agent: None,
                        id: id.clone(),
                        questions: asked
                            .into_iter()
                            .map(|one| Question {
                                header: one.header,
                                text: one.question,
                                options: one.options,
                                selection: if one.multi_select.unwrap_or(false)
                                {
                                    Selection::Many
                                } else {
                                    Selection::One
                                },
                            })
                            .collect(),
                        tool_use_id,
                    },
                    None,
                )
            } else {
                let offered = grant(permission_suggestions);
                (
                    ClaudeEvent::PermissionRequested {
                        agent: None,
                        id: id.clone(),
                        tool: tool_kind(&tool_name, &input),
                        tool_name,
                        tool_use_id,
                        for_session: offered
                            .as_ref()
                            .map(|session_grant| session_grant.label.clone()),
                    },
                    offered,
                )
            };
            Inbound::Permission {
                id,
                open: Open { input, grant },
                parent_tool_use_id: parent_tool_use_id.or_else(|| {
                    request
                        .get("parent_tool_use_id")
                        .and_then(Value::as_str)
                        .map(String::from)
                }),
                event,
            }
        }
        Ok(ControlRequest::CanUseTool {
            tool_use_id: None, ..
        }) => Inbound::UnsupportedControlRequest {
            request_id,
            subtype: String::from("can_use_tool without tool_use_id"),
        },
        Err(_) => Inbound::UnsupportedControlRequest {
            request_id,
            subtype: request
                .get("subtype")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        },
    }
}

fn system_event(system: System, raw: Value) -> ClaudeEvent {
    match system {
        System::Init { session_id } => ClaudeEvent::TurnStarted {
            session_id: SessionId(session_id),
        },
        System::TaskStarted {
            task_id,
            tool_use_id: Some(tool_use_id),
            description,
            task_type: Some(task_type),
            subagent_type,
        } if task_type == LOCAL_AGENT => ClaudeEvent::SubagentStarted {
            agent: task_id,
            tool_use_id,
            description,
            kind: subagent_type,
        },
        System::TaskStarted { .. } => ClaudeEvent::Unknown(raw),
        System::TaskNotification {
            task_id,
            status,
            summary,
        } => ClaudeEvent::SubagentEnded {
            agent: task_id,
            outcome: match status {
                TaskEnd::Completed => SubagentOutcome::Finished,
                TaskEnd::Failed => SubagentOutcome::Failed,
                TaskEnd::Stopped => SubagentOutcome::Stopped,
            },
            summary: summary.filter(|report| !report.is_empty()),
        },
    }
}

fn entry_event(role: Role, entry: Entry) -> Inbound {
    match (entry.parent_tool_use_id, entry.agent_id) {
        (None, _) => message_event(role, entry.message),
        (Some(_), Some(agent)) => {
            Inbound::Event(ClaudeEvent::SubagentMessage {
                agent,
                role,
                content: entry.message.content.into_iter().map(block).collect(),
            })
        }
        (Some(parent), None) => {
            Inbound::Event(ClaudeEvent::UnidentifiedSubagentMessage {
                parent,
                role,
                content: entry.message.content.into_iter().map(block).collect(),
            })
        }
    }
}

fn message_event(role: Role, message: Message) -> Inbound {
    Inbound::Event(ClaudeEvent::Message {
        role,
        content: message.content.into_iter().map(block).collect(),
    })
}

fn block(raw: Value) -> Block {
    match serde_json::from_value::<ContentBlock>(raw.clone()) {
        Ok(ContentBlock::Text { text }) => Block::Text(text),
        Ok(ContentBlock::Thinking { thinking }) => Block::Thinking(thinking),
        Ok(ContentBlock::ToolUse { id, name, input }) => {
            match (name.as_str(), todos(&input)) {
                (TODO_WRITE, Ok(steps)) => Block::Checklist(steps),
                (_, _) => Block::ToolUse {
                    tool: tool_kind(&name, &input),
                    id,
                    name,
                },
            }
        }
        Ok(ContentBlock::ToolResult {
            tool_use_id,
            content,
            is_error,
        }) => Block::ToolResult {
            tool_use_id,
            content: content.unwrap_or(Value::Null),
            outcome: tool_outcome(is_error),
        },
        Err(_) => Block::Other(raw),
    }
}

const SUPPORTED_VERSIONS: [&str; 7] = [
    "2.1.316", "2.1.317", "2.1.318", "2.1.319", "2.1.320", "2.1.321", "2.1.322",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnsupportedVersion {
    Unreported,
    Outside { found: String, supported: String },
}

#[derive(Deserialize)]
struct InitializeResponse {
    claude_code_version: String,
}

#[derive(Deserialize)]
struct InitializeModels {
    models: Vec<ModelRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelRow {
    value: String,
    resolved_model: Option<String>,
    display_name: String,
    description: String,
    supported_effort_levels: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Applied {
    pub model: String,
    pub effort: Option<String>,
}

#[derive(Deserialize)]
struct Settings {
    applied: Applied,
}

pub fn applied(settings: Value) -> serde_json::Result<Applied> {
    serde_json::from_value::<Settings>(settings).map(|parsed| parsed.applied)
}

const DEFAULT_ROW: &str = "default";

#[must_use]
pub fn models(initialize: &Value) -> Models {
    let rows = serde_json::from_value::<InitializeModels>(initialize.clone())
        .map_or(Vec::new(), |listed| listed.models);
    let resolved = rows
        .iter()
        .find(|row| row.value == DEFAULT_ROW)
        .and_then(|row| row.resolved_model.clone());
    let named = rows
        .into_iter()
        .filter(|row| row.value != DEFAULT_ROW)
        .collect::<Vec<ModelRow>>();
    let default = named
        .iter()
        .find(|row| resolved.is_some() && row.resolved_model == resolved)
        .map(|row| ModelId(row.value.clone()));
    Models {
        choices: named
            .into_iter()
            .map(|row| ModelChoice {
                id: ModelId(row.value),
                name: row.display_name,
                description: row.description,
                efforts: Effort::listed(
                    &row.supported_effort_levels
                        .iter()
                        .flatten()
                        .map(String::as_str)
                        .collect::<Vec<_>>(),
                ),
            })
            .collect(),
        default,
    }
}

pub fn check_version(initialize: Value) -> Result<(), UnsupportedVersion> {
    let found = serde_json::from_value::<InitializeResponse>(initialize)
        .map_err(|_| UnsupportedVersion::Unreported)?
        .claude_code_version;
    if SUPPORTED_VERSIONS.contains(&found.as_str()) {
        return Ok(());
    }
    let [first, .., last] = SUPPORTED_VERSIONS;
    Err(UnsupportedVersion::Outside {
        found,
        supported: format!("{first} to {last}"),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlCall {
    Initialize,
    Interrupt,
    SetPermissionMode(PermissionMode),
    GetSettings,
    SetEffort(Effort),
}

impl ControlCall {
    #[must_use]
    pub const fn subtype(&self) -> &str {
        match self {
            Self::Initialize => "initialize",
            Self::Interrupt => "interrupt",
            Self::SetPermissionMode(_) => "set_permission_mode",
            Self::GetSettings => "get_settings",
            Self::SetEffort(_) => "apply_flag_settings",
        }
    }
}

pub enum Outbound {
    User(String),
    Control {
        request_id: String,
        call: ControlCall,
    },
    Permission {
        id: PermissionRequestId,
        decision: PermissionDecision,
        open: Open,
    },
    ControlError {
        request_id: String,
        message: String,
    },
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Line {
    User {
        message: UserMessage,
    },
    ControlRequest {
        request_id: String,
        request: Request,
    },
    ControlResponse {
        response: Reply,
    },
}

#[derive(Serialize)]
struct UserMessage {
    role: String,
    content: Vec<TextBlock>,
}

#[derive(Serialize)]
struct TextBlock {
    text: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Serialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
enum Request {
    Initialize,
    Interrupt,
    SetPermissionMode { mode: String },
    GetSettings,
    ApplyFlagSettings { settings: FlagSettings },
}

#[derive(Serialize)]
struct FlagSettings {
    #[serde(rename = "effortLevel")]
    effort_level: String,
}

#[derive(Serialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
enum Reply {
    Success { request_id: String, response: Value },
    Error { request_id: String, error: String },
}

#[derive(Serialize)]
#[serde(tag = "behavior", rename_all = "snake_case")]
enum Verdict {
    Allow {
        #[serde(rename = "updatedInput")]
        updated_input: Value,
        #[serde(
            rename = "updatedPermissions",
            skip_serializing_if = "Option::is_none"
        )]
        updated_permissions: Option<Vec<Update>>,
    },
    Deny {
        message: String,
    },
}

pub fn encode(msg: Outbound) -> serde_json::Result<String> {
    serde_json::to_string(&match msg {
        Outbound::User(text) => Line::User {
            message: UserMessage {
                role: String::from("user"),
                content: Vec::from([TextBlock {
                    text,
                    kind: String::from("text"),
                }]),
            },
        },
        Outbound::Control { request_id, call } => Line::ControlRequest {
            request_id,
            request: match call {
                ControlCall::Initialize => Request::Initialize,
                ControlCall::Interrupt => Request::Interrupt,
                ControlCall::SetPermissionMode(mode) => {
                    Request::SetPermissionMode {
                        mode: String::from(mode.wire()),
                    }
                }
                ControlCall::GetSettings => Request::GetSettings,
                ControlCall::SetEffort(effort) => Request::ApplyFlagSettings {
                    settings: FlagSettings {
                        effort_level: String::from(effort.wire()),
                    },
                },
            },
        },
        Outbound::Permission { id, decision, open } => Line::ControlResponse {
            response: Reply::Success {
                request_id: id.0,
                response: serde_json::to_value(verdict(decision, open)?)?,
            },
        },
        Outbound::ControlError {
            request_id,
            message,
        } => Line::ControlResponse {
            response: Reply::Error {
                request_id,
                error: message,
            },
        },
    })
}

fn verdict(
    decision: PermissionDecision,
    open: Open,
) -> serde_json::Result<Verdict> {
    Ok(match decision {
        PermissionDecision::Allow => Verdict::Allow {
            updated_input: open.input,
            updated_permissions: None,
        },
        PermissionDecision::AllowForSession => Verdict::Allow {
            updated_input: open.input,
            updated_permissions: Some(
                open.grant.into_iter().map(|grant| grant.update).collect(),
            ),
        },
        PermissionDecision::Answer(answers) => Verdict::Allow {
            updated_input: answered(open.input, answers)?,
            updated_permissions: None,
        },
        PermissionDecision::Deny { message } => Verdict::Deny { message },
    })
}

fn answered(input: Value, given: Vec<Answer>) -> serde_json::Result<Value> {
    let prompts = questions(&input)?;
    if prompts.len() != given.len() {
        return Err(serde::de::Error::custom("wrong number of answers"));
    }
    let answers = prompts
        .into_iter()
        .zip(given)
        .map(|(asked, answer)| {
            (asked.question, Value::String(answer.0.join(", ")))
        })
        .collect::<serde_json::Map<String, Value>>();
    Ok(match input {
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .chain([(String::from("answers"), Value::Object(answers))])
                .collect(),
        ),
        other => other,
    })
}

#[cfg(test)]
mod tests;
