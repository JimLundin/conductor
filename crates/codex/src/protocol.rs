use alloc::collections::BTreeSet;

use agents::Exit;
use agents::{
    Answer, Change, ChecklistEntry, ChecklistStatus, Effort, FileChange,
    ModelChoice, ModelId, Models, Question, QuestionOption, Selection,
    ToolCallId, ToolKind, ToolOutcome, ToolPhase, TurnOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::prelude::*;

pub const INITIALIZE: &str = "initialize";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThreadId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TurnId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ApprovalId(pub String);

impl ApprovalId {
    #[must_use]
    pub fn of(id: &RequestId) -> Self {
        Self(match id {
            RequestId::Integer(n) => format!("integer:{n}"),
            RequestId::String(s) => format!("string:{s}"),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    Integer(i64),
    String(String),
}

impl RequestId {
    fn read(id: &Value) -> Option<Self> {
        serde_json::from_value(id.clone()).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalPolicy {
    Untrusted,
    OnRequest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sandbox {
    ReadOnly,
    WorkspaceWrite,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadOptions {
    pub cwd: String,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub approval_policy: ApprovalPolicy,
    pub sandbox: Sandbox,
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, Copy)]
enum ItemPhase {
    Started,
    Completed,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ChangeKind {
    Add,
    Delete,
    Update,
}

#[derive(Deserialize)]
struct WireFileChange {
    path: String,
    kind: ChangeKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionAsk {
    Network,
    Read(Vec<String>),
    Write(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalKind {
    Command {
        command: Option<String>,
        cwd: Option<String>,
        reason: Option<String>,
    },
    FileChange {
        reason: Option<String>,
    },
    Permissions {
        reason: Option<String>,
        asks: Vec<PermissionAsk>,
    },
    UserInput {
        questions: Vec<Question>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildEvent {
    ThreadStarted {
        parent: ThreadId,
        name: Option<String>,
        kind: Option<String>,
    },
    Collaboration {
        spawn: Option<SpawnCall>,
        states: Vec<(ThreadId, ChildState)>,
    },
    Activity {
        call: ToolCallId,
        agent: ThreadId,
        path: String,
        activity: ChildActivity,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnCall {
    pub call: ToolCallId,
    pub description: Option<String>,
    pub agents: Vec<ThreadId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ChildState {
    pub status: ChildStatus,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChildStatus {
    PendingInit,
    Running,
    Interrupted,
    Completed,
    Errored,
    Shutdown,
    NotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChildActivity {
    Started,
    Interacted,
    Interrupted,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadEvent {
    Started,
    Child(ChildEvent),
    TurnStarted {
        turn: TurnId,
    },
    TurnCompleted {
        turn: TurnId,
        outcome: TurnOutcome,
    },
    AgentDelta {
        turn: TurnId,
        text: String,
    },
    AgentMessage {
        turn: TurnId,
        text: String,
    },
    ReasoningDelta {
        turn: TurnId,
        text: String,
    },
    Reasoning {
        turn: TurnId,
        text: String,
    },
    ToolCall {
        turn: TurnId,
        call: ToolCallId,
        phase: ToolPhase,
    },
    ApprovalRequested {
        id: ApprovalId,
        turn: TurnId,
        item: String,
        kind: ApprovalKind,
    },
    SecretQuestionDeclined {
        turn: TurnId,
    },
    ApprovalCancelled {
        id: ApprovalId,
    },
    PlanUpdated {
        turn: TurnId,
        steps: Vec<ChecklistEntry>,
    },
    SettingsChanged(ThreadSettings),
    Unknown(Value),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodexEvent {
    Thread {
        thread: ThreadId,
        event: ThreadEvent,
    },
    Exited {
        status: Exit,
    },
    Unknown(Value),
}

impl CodexEvent {
    #[must_use]
    pub const fn diagnostic(&self) -> (&'static str, Option<&ThreadId>) {
        match self {
            Self::Thread { thread, event } => (
                match event {
                    ThreadEvent::Started => "thread_started",
                    ThreadEvent::Child(_) => "subagent",
                    ThreadEvent::TurnStarted { .. } => "turn_started",
                    ThreadEvent::TurnCompleted { .. } => "turn_completed",
                    ThreadEvent::AgentDelta { .. } => "agent_delta",
                    ThreadEvent::AgentMessage { .. } => "agent_message",
                    ThreadEvent::ReasoningDelta { .. } => "reasoning_delta",
                    ThreadEvent::Reasoning { .. } => "reasoning",
                    ThreadEvent::ToolCall { .. } => "tool_call",
                    ThreadEvent::ApprovalRequested { .. } => {
                        "approval_requested"
                    }
                    ThreadEvent::SecretQuestionDeclined { .. } => {
                        "secret_question_declined"
                    }
                    ThreadEvent::ApprovalCancelled { .. } => {
                        "approval_cancelled"
                    }
                    ThreadEvent::PlanUpdated { .. } => "plan_updated",
                    ThreadEvent::SettingsChanged(_) => {
                        "thread_settings_changed"
                    }
                    ThreadEvent::Unknown(_) => "unknown",
                },
                Some(thread),
            ),
            Self::Exited { .. } => ("exited", None),
            Self::Unknown(_) => ("unknown", None),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Accept,
    AcceptForSession,
    Decline,
    Answer(Vec<Answer>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerShape {
    Command,
    FileChange,
    Permissions(Value),
    UserInput(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inbound {
    Event(CodexEvent),
    Response {
        id: RequestId,
        outcome: Result<Value, ResponseError>,
    },
    Approval {
        rpc_id: RequestId,
        thread: ThreadId,
        shape: AnswerShape,
        event: ThreadEvent,
    },
    Resolved {
        thread: ThreadId,
        rpc_id: RequestId,
    },
    Unsupported {
        rpc_id: RequestId,
        method: String,
        event: CodexEvent,
    },
    Declined {
        rpc_id: RequestId,
        event: CodexEvent,
    },
}

#[derive(Deserialize)]
#[serde(tag = "method", content = "params")]
enum ServerRequest {
    #[serde(rename = "item/commandExecution/requestApproval")]
    Command {
        command: Option<String>,
        cwd: Option<String>,
        reason: Option<String>,
    },
    #[serde(rename = "item/fileChange/requestApproval")]
    FileChange { reason: Option<String> },
    #[serde(rename = "item/permissions/requestApproval")]
    Permissions {
        reason: Option<String>,
        permissions: PermissionProfile,
    },
    #[serde(rename = "item/tool/requestUserInput")]
    UserInput { questions: Vec<WireQuestion> },
}

#[derive(Deserialize)]
struct WireQuestion {
    id: String,
    header: String,
    question: String,
    options: Option<Vec<QuestionOption>>,
    #[serde(rename = "isSecret")]
    is_secret: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    #[serde(rename = "threadId")]
    thread: String,
    #[serde(rename = "turnId")]
    turn: String,
    #[serde(rename = "itemId")]
    item: String,
}

#[derive(Deserialize)]
#[serde(tag = "method", content = "params")]
enum Notification {
    #[serde(rename = "thread/started")]
    ThreadStarted { thread: StartedThread },
    #[serde(rename = "turn/started")]
    TurnStarted {
        #[serde(rename = "threadId")]
        thread_id: String,
        turn: Turn,
    },
    #[serde(rename = "turn/completed")]
    TurnCompleted {
        #[serde(rename = "threadId")]
        thread_id: String,
        turn: Turn,
    },
    #[serde(rename = "item/agentMessage/delta")]
    AgentMessageDelta {
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "turnId")]
        turn_id: String,
        delta: String,
    },
    #[serde(rename = "item/reasoning/summaryTextDelta")]
    ReasoningSummaryTextDelta {
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "turnId")]
        turn_id: String,
        delta: String,
    },
    #[serde(rename = "serverRequest/resolved")]
    ServerRequestResolved {
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "requestId")]
        request_id: Value,
    },
    #[serde(rename = "item/started")]
    ItemStarted {
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "turnId")]
        turn_id: String,
        item: ThreadItem,
    },
    #[serde(rename = "item/completed")]
    ItemCompleted {
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "turnId")]
        turn_id: String,
        item: ThreadItem,
    },
    #[serde(rename = "turn/plan/updated")]
    PlanUpdated {
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "turnId")]
        turn_id: String,
        plan: Vec<WirePlanStep>,
    },
    #[serde(rename = "thread/settings/updated")]
    SettingsUpdated {
        #[serde(rename = "threadId")]
        thread_id: String,
        #[serde(rename = "threadSettings")]
        settings: WireSettings,
    },
}

#[derive(Deserialize)]
struct WirePlanStep {
    step: String,
    status: WirePlanStatus,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum WirePlanStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Deserialize)]
struct WireSettings {
    model: String,
    effort: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartedThread {
    id: String,
    source: Option<Value>,
    agent_nickname: Option<String>,
    agent_role: Option<String>,
}

#[derive(Deserialize)]
struct ThreadSpawn {
    parent_thread_id: String,
    agent_nickname: Option<String>,
    agent_role: Option<String>,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Turn {
    id: String,
    status: TurnStatus,
    error: Option<TurnError>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum TurnStatus {
    Completed,
    Interrupted,
    Failed,
    InProgress,
}

#[derive(Deserialize)]
struct TurnError {
    message: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ThreadItem {
    AgentMessage {
        text: String,
    },
    Reasoning {
        summary: Vec<String>,
    },
    CommandExecution {
        id: String,
        command: String,
        status: String,
    },
    FileChange {
        id: String,
        changes: Vec<WireFileChange>,
        status: String,
    },
    #[serde(rename_all = "camelCase")]
    CollabAgentToolCall {
        id: String,
        tool: String,
        sender_thread_id: String,
        receiver_thread_ids: Vec<String>,
        prompt: Option<String>,
        agents_states: alloc::collections::BTreeMap<String, ChildState>,
    },
    #[serde(rename_all = "camelCase")]
    SubAgentActivity {
        id: String,
        agent_thread_id: String,
        agent_path: String,
        kind: ChildActivity,
    },
}

#[derive(Serialize, Deserialize)]
struct PermissionProfile {
    #[serde(skip_serializing_if = "Option::is_none")]
    network: Option<Network>,
    #[serde(rename = "fileSystem")]
    #[serde(skip_serializing_if = "Option::is_none")]
    file_system: Option<FileSystem>,
}

#[derive(Serialize, Deserialize)]
struct Network {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
}

#[derive(Serialize, Deserialize)]
struct FileSystem {
    #[serde(skip_serializing_if = "Option::is_none")]
    read: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    write: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    entries: Option<Vec<FileSystemEntry>>,
}

#[derive(Serialize, Deserialize)]
struct FileSystemEntry {
    access: Access,
    path: Place,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Access {
    Read,
    Write,
    Deny,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Place {
    Path {
        path: String,
    },
    #[serde(rename = "glob_pattern")]
    GlobPattern {
        pattern: String,
    },
    Special {
        value: SpecialPlace,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum SpecialPlace {
    Root,
    Minimal,
    ProjectRoots {
        #[serde(skip_serializing_if = "Option::is_none")]
        subpath: Option<String>,
    },
    Tmpdir,
    SlashTmp,
    Unknown {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        subpath: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResponseError {
    Rejected(String),
    Malformed(&'static str),
}

pub fn parse_line(line: &str) -> serde_json::Result<Inbound> {
    let raw = serde_json::from_str::<Value>(line)?;
    let rpc_id = raw.get("id").and_then(RequestId::read);
    let rpc_method = raw.get("method").and_then(Value::as_str);
    Ok(match (rpc_id, rpc_method) {
        (Some(id), Some(method))
            if raw.get("result").is_none() && raw.get("error").is_none() =>
        {
            request(id, method.to_owned(), raw.get("params").cloned(), raw)
        }
        (Some(id), _) => Inbound::Response {
            id,
            outcome: response(&raw),
        },
        (None, Some(_)) => notification(raw),
        (None, None) => Inbound::Event(thread_unknown(raw)),
    })
}

fn response(raw: &Value) -> Result<Value, ResponseError> {
    match (raw.get("method"), raw.get("result"), raw.get("error")) {
        (None, Some(result), None) => Ok(result.clone()),
        (None, None, Some(error)) => {
            Err(serde_json::from_value::<RpcError>(error.clone()).map_or(
                ResponseError::Malformed("malformed JSON-RPC error response"),
                |decoded| ResponseError::Rejected(decoded.message),
            ))
        }
        _ => Err(ResponseError::Malformed("malformed JSON-RPC response")),
    }
}

enum Served {
    Asked(Asked),
    Secret,
}

struct Asked {
    shape: AnswerShape,
    kind: ApprovalKind,
}

fn permission_asks(profile: &PermissionProfile) -> Vec<PermissionAsk> {
    let network = profile
        .network
        .as_ref()
        .and_then(|network| network.enabled)
        .and_then(|enabled| enabled.then_some(PermissionAsk::Network));
    let (read, write) = profile.file_system.as_ref().map_or_else(
        || (Vec::new(), Vec::new()),
        |file_system| {
            (
                listed(
                    file_system.read.as_deref(),
                    file_system.entries.as_deref(),
                    &Access::Read,
                ),
                listed(
                    file_system.write.as_deref(),
                    file_system.entries.as_deref(),
                    &Access::Write,
                ),
            )
        },
    );
    network
        .into_iter()
        .chain(
            Some(read)
                .filter(|paths| !paths.is_empty())
                .map(PermissionAsk::Read),
        )
        .chain(
            Some(write)
                .filter(|paths| !paths.is_empty())
                .map(PermissionAsk::Write),
        )
        .collect()
}

fn listed(
    plain: Option<&[String]>,
    entries: Option<&[FileSystemEntry]>,
    access: &Access,
) -> Vec<String> {
    plain
        .into_iter()
        .flatten()
        .cloned()
        .chain(
            entries
                .into_iter()
                .flatten()
                .filter(|entry| &entry.access == access)
                .map(|entry| place(&entry.path)),
        )
        .collect()
}

fn place(target: &Place) -> String {
    match target {
        Place::Path { path } => path.clone(),
        Place::GlobPattern { pattern } => pattern.clone(),
        Place::Special { value } => match value {
            SpecialPlace::Root => String::from("/"),
            SpecialPlace::Minimal => String::from("the minimal system paths"),
            SpecialPlace::ProjectRoots { subpath: None } => {
                String::from("the project roots")
            }
            SpecialPlace::ProjectRoots {
                subpath: Some(subpath),
            } => format!("{subpath} in the project roots"),
            SpecialPlace::Tmpdir => String::from("$TMPDIR"),
            SpecialPlace::SlashTmp => String::from("/tmp"),
            SpecialPlace::Unknown {
                path,
                subpath: None,
            } => path.clone(),
            SpecialPlace::Unknown {
                path,
                subpath: Some(subpath),
            } => format!("{path}/{subpath}"),
        },
    }
}

fn served(request: ServerRequest) -> serde_json::Result<Served> {
    match request {
        ServerRequest::UserInput { questions } => {
            if questions
                .iter()
                .any(|question| question.is_secret == Some(true))
            {
                return Ok(Served::Secret);
            }
            let keys = questions
                .iter()
                .map(|one| &one.id)
                .collect::<BTreeSet<&String>>();
            if keys.len() != questions.len() {
                return Err(serde::de::Error::custom("duplicate question ID"));
            }
            asked(ServerRequest::UserInput { questions }).map(Served::Asked)
        }
        other => asked(other).map(Served::Asked),
    }
}

fn asked(request: ServerRequest) -> serde_json::Result<Asked> {
    Ok(match request {
        ServerRequest::Command {
            command,
            cwd,
            reason,
        } => Asked {
            shape: AnswerShape::Command,
            kind: ApprovalKind::Command {
                command,
                cwd,
                reason,
            },
        },
        ServerRequest::FileChange { reason } => Asked {
            shape: AnswerShape::FileChange,
            kind: ApprovalKind::FileChange { reason },
        },
        ServerRequest::Permissions {
            reason,
            permissions,
        } => Asked {
            kind: ApprovalKind::Permissions {
                reason,
                asks: permission_asks(&permissions),
            },
            shape: AnswerShape::Permissions(serde_json::to_value(permissions)?),
        },
        ServerRequest::UserInput { questions } => Asked {
            shape: AnswerShape::UserInput(
                questions
                    .iter()
                    .map(|question| question.id.clone())
                    .collect(),
            ),
            kind: ApprovalKind::UserInput {
                questions: questions
                    .into_iter()
                    .map(|question| Question {
                        header: question.header,
                        text: question.question,
                        options: question.options.unwrap_or_default(),
                        selection: Selection::One,
                    })
                    .collect(),
            },
        },
    })
}

fn request(
    rpc_id: RequestId,
    method: String,
    params: Option<Value>,
    raw: Value,
) -> Inbound {
    let served = serde_json::from_value::<ServerRequest>(raw.clone())
        .and_then(served)
        .and_then(|served| {
            serde_json::from_value::<Target>(params.unwrap_or(Value::Null))
                .map(|target| (served, target))
        });
    match served {
        Ok((Served::Secret, target)) => Inbound::Declined {
            rpc_id,
            event: CodexEvent::Thread {
                thread: ThreadId(target.thread),
                event: ThreadEvent::SecretQuestionDeclined {
                    turn: TurnId(target.turn),
                },
            },
        },
        Ok((Served::Asked(asked), target)) => Inbound::Approval {
            thread: ThreadId(target.thread),
            shape: asked.shape,
            event: ThreadEvent::ApprovalRequested {
                id: ApprovalId::of(&rpc_id),
                turn: TurnId(target.turn),
                item: target.item,
                kind: asked.kind,
            },
            rpc_id,
        },
        Err(_) => Inbound::Unsupported {
            rpc_id,
            method,
            event: thread_unknown(raw),
        },
    }
}

const fn on_thread(thread: String, event: ThreadEvent) -> Inbound {
    Inbound::Event(CodexEvent::Thread {
        thread: ThreadId(thread),
        event,
    })
}

fn notification(raw: Value) -> Inbound {
    match serde_json::from_value::<Notification>(raw.clone()) {
        Ok(Notification::ThreadStarted { thread }) => {
            let event = thread
                .source
                .and_then(|source| {
                    serde_json::from_value::<ThreadSpawn>(
                        source.pointer("/subAgent/thread_spawn")?.clone(),
                    )
                    .ok()
                })
                .map_or(ThreadEvent::Started, |spawn| {
                    ThreadEvent::Child(ChildEvent::ThreadStarted {
                        parent: ThreadId(spawn.parent_thread_id),
                        name: spawn.agent_nickname.or(thread.agent_nickname),
                        kind: spawn.agent_role.or(thread.agent_role),
                    })
                });
            on_thread(thread.id, event)
        }
        Ok(Notification::TurnStarted { thread_id, turn }) => on_thread(
            thread_id,
            ThreadEvent::TurnStarted {
                turn: TurnId(turn.id),
            },
        ),
        Ok(Notification::TurnCompleted { thread_id, turn }) => {
            on_thread(thread_id, turn_completed(turn))
        }
        Ok(Notification::AgentMessageDelta {
            thread_id,
            turn_id,
            delta,
        }) => on_thread(
            thread_id,
            ThreadEvent::AgentDelta {
                turn: TurnId(turn_id),
                text: delta,
            },
        ),
        Ok(Notification::ReasoningSummaryTextDelta {
            thread_id,
            turn_id,
            delta,
        }) => on_thread(
            thread_id,
            ThreadEvent::ReasoningDelta {
                turn: TurnId(turn_id),
                text: delta,
            },
        ),
        Ok(Notification::ServerRequestResolved {
            thread_id,
            request_id,
        }) => RequestId::read(&request_id).map_or_else(
            || Inbound::Event(thread_unknown(raw)),
            |rpc_id| Inbound::Resolved {
                thread: ThreadId(thread_id),
                rpc_id,
            },
        ),
        Ok(Notification::ItemStarted {
            item: ThreadItem::AgentMessage { .. } | ThreadItem::Reasoning { .. },
            ..
        })
        | Err(_) => Inbound::Event(thread_unknown(raw)),
        Ok(Notification::ItemStarted {
            thread_id,
            turn_id,
            item,
        }) => item_event(thread_id, turn_id, ItemPhase::Started, item),
        Ok(Notification::ItemCompleted {
            thread_id,
            turn_id,
            item,
        }) => item_event(thread_id, turn_id, ItemPhase::Completed, item),
        Ok(Notification::PlanUpdated {
            thread_id,
            turn_id,
            plan,
        }) => on_thread(
            thread_id,
            ThreadEvent::PlanUpdated {
                turn: TurnId(turn_id),
                steps: plan.into_iter().map(plan_step).collect(),
            },
        ),
        Ok(Notification::SettingsUpdated {
            thread_id,
            settings,
        }) => on_thread(
            thread_id,
            ThreadEvent::SettingsChanged(ThreadSettings {
                model: settings.model,
                effort: settings.effort.as_deref().and_then(Effort::parse),
            }),
        ),
    }
}

fn turn_completed(turn: Turn) -> ThreadEvent {
    let outcome = match turn.status {
        TurnStatus::Completed => TurnOutcome::Completed,
        TurnStatus::Interrupted => TurnOutcome::Interrupted,
        TurnStatus::Failed | TurnStatus::InProgress => TurnOutcome::Failed {
            message: turn
                .error
                .map_or_else(|| String::from("the turn failed"), |e| e.message),
        },
    };
    ThreadEvent::TurnCompleted {
        turn: TurnId(turn.id),
        outcome,
    }
}

fn plan_step(step: WirePlanStep) -> ChecklistEntry {
    ChecklistEntry {
        text: step.step,
        status: match step.status {
            WirePlanStatus::Pending => ChecklistStatus::Pending,
            WirePlanStatus::InProgress => ChecklistStatus::InProgress,
            WirePlanStatus::Completed => ChecklistStatus::Completed,
        },
    }
}

fn item_event(
    thread: String,
    turn_id: String,
    phase: ItemPhase,
    item: ThreadItem,
) -> Inbound {
    let turn = TurnId(turn_id);
    let event = match item {
        ThreadItem::AgentMessage { text } => {
            ThreadEvent::AgentMessage { turn, text }
        }
        ThreadItem::Reasoning { summary } => ThreadEvent::Reasoning {
            turn,
            text: summary.join("\n\n"),
        },
        ThreadItem::CollabAgentToolCall {
            id,
            tool,
            sender_thread_id,
            receiver_thread_ids,
            prompt,
            agents_states,
        } if sender_thread_id == thread => {
            ThreadEvent::Child(ChildEvent::Collaboration {
                spawn: (tool == "spawnAgent").then(|| SpawnCall {
                    call: ToolCallId(id),
                    description: prompt.filter(|text| !text.trim().is_empty()),
                    agents: receiver_thread_ids
                        .into_iter()
                        .map(ThreadId)
                        .collect(),
                }),
                states: agents_states
                    .into_iter()
                    .map(|(id, state)| (ThreadId(id), state))
                    .collect(),
            })
        }
        ThreadItem::CollabAgentToolCall { .. } => ThreadEvent::Started,
        ThreadItem::SubAgentActivity {
            id,
            agent_thread_id,
            agent_path,
            kind,
        } => ThreadEvent::Child(ChildEvent::Activity {
            call: ToolCallId(id),
            agent: ThreadId(agent_thread_id),
            path: agent_path,
            activity: kind,
        }),
        ThreadItem::CommandExecution {
            id,
            command,
            status,
        } => {
            tool_event(turn, id, phase, ToolKind::Command { command }, &status)
        }
        ThreadItem::FileChange {
            id,
            changes,
            status,
        } => tool_event(
            turn,
            id,
            phase,
            ToolKind::FileChange {
                files: changes
                    .into_iter()
                    .map(|file| FileChange {
                        path: file.path,
                        change: match file.kind {
                            ChangeKind::Add => Change::Write,
                            ChangeKind::Update => Change::Edit,
                            ChangeKind::Delete => Change::Delete,
                        },
                    })
                    .collect(),
            },
            &status,
        ),
    };
    on_thread(thread, event)
}

fn tool_event(
    turn: TurnId,
    id: String,
    phase: ItemPhase,
    tool: ToolKind,
    status: &str,
) -> ThreadEvent {
    ThreadEvent::ToolCall {
        turn,
        call: ToolCallId(id),
        phase: match phase {
            ItemPhase::Started => ToolPhase::Started { tool },
            ItemPhase::Completed => ToolPhase::Finished {
                outcome: match status {
                    "completed" => ToolOutcome::Succeeded,
                    "declined" => ToolOutcome::Declined,
                    _ => ToolOutcome::Failed,
                },
            },
        },
    }
}

fn thread_unknown(raw: Value) -> CodexEvent {
    let thread = raw
        .pointer("/params/threadId")
        .or_else(|| raw.pointer("/params/thread/id"))
        .and_then(Value::as_str);
    match thread {
        Some(id) => CodexEvent::Thread {
            thread: ThreadId(id.to_owned()),
            event: ThreadEvent::Unknown(raw),
        },
        None => CodexEvent::Unknown(raw),
    }
}

#[derive(Debug, Clone)]
pub enum Call {
    Initialize,
    ModelList,
    ThreadStart(ThreadOptions),
    ThreadResume(ThreadId, ThreadOptions),
    TurnStart {
        thread: ThreadId,
        text: String,
        effort: Option<Effort>,
    },
    TurnInterrupt {
        thread: ThreadId,
        turn: TurnId,
    },
}

impl Call {
    #[must_use]
    pub fn open(options: ThreadOptions, resume: Option<ThreadId>) -> Self {
        match resume {
            Some(thread) => Self::ThreadResume(thread, options),
            None => Self::ThreadStart(options),
        }
    }
}

impl Call {
    #[must_use]
    pub const fn method(&self) -> &'static str {
        match self {
            Self::Initialize => INITIALIZE,
            Self::ModelList => "model/list",
            Self::ThreadStart(_) => "thread/start",
            Self::ThreadResume(_, _) => "thread/resume",
            Self::TurnStart { .. } => "turn/start",
            Self::TurnInterrupt { .. } => "turn/interrupt",
        }
    }

    fn params(&self) -> Value {
        match self {
            Self::Initialize => json!({
                "clientInfo": {"name": "conductor", "version": env!("CARGO_PKG_VERSION")},
                "capabilities": {"experimentalApi": true},
            }),
            Self::ModelList => json!({}),
            Self::ThreadStart(opts) => thread_params(None, opts),
            Self::ThreadResume(thread, opts) => {
                thread_params(Some(thread), opts)
            }
            Self::TurnStart {
                thread,
                text,
                effort,
            } => {
                let input = Value::Array(Vec::from([
                    json!({"type": "text", "text": text}),
                ]));
                let mut params = json!({"threadId": thread.0, "input": input});
                if let Some(level) = effort {
                    params["effort"] = Value::from(level.wire());
                }
                params
            }
            Self::TurnInterrupt { thread, turn } => {
                json!({"threadId": thread.0, "turnId": turn.0})
            }
        }
    }
}

fn thread_params(resume: Option<&ThreadId>, opts: &ThreadOptions) -> Value {
    let mut params = json!({
        "approvalPolicy": opts.approval_policy,
        "sandbox": opts.sandbox,
        "cwd": opts.cwd,
        "config": {
            "features": {"default_mode_request_user_input": true},
            "tools": {"update_plan": {"enabled": true}},
            "model_reasoning_summary": "auto",
        },
    });
    if let Some(thread) = resume {
        params["threadId"] = Value::from(thread.0.as_str());
    }
    if let Some(model) = &opts.model {
        params["model"] = Value::from(model.as_str());
    }
    if let Some(instructions) = &opts.instructions {
        params["developerInstructions"] = Value::from(instructions.as_str());
    }
    if let Some(effort) = &opts.effort {
        params["config"]["model_reasoning_effort"] = Value::from(effort.wire());
    }
    params
}

#[derive(Deserialize)]
struct ModelList {
    data: Vec<Model>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    id: String,
    display_name: String,
    description: String,
    hidden: Option<bool>,
    is_default: Option<bool>,
    supported_reasoning_efforts: Vec<SupportedEffort>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SupportedEffort {
    reasoning_effort: String,
}

pub fn models(result: Value) -> serde_json::Result<Models> {
    let list = serde_json::from_value::<ModelList>(result)?;
    let shown = list
        .data
        .into_iter()
        .filter(|m| m.hidden != Some(true))
        .collect::<Vec<Model>>();
    Ok(Models {
        default: shown
            .iter()
            .find(|m| m.is_default == Some(true))
            .map(|m| ModelId(m.id.clone())),
        choices: shown
            .into_iter()
            .map(|m| ModelChoice {
                id: ModelId(m.id),
                name: m.display_name,
                description: m.description,
                efforts: Effort::listed(
                    &m.supported_reasoning_efforts
                        .iter()
                        .map(|e| e.reasoning_effort.as_str())
                        .collect::<Vec<_>>(),
                ),
            })
            .collect(),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadResponse {
    thread: Id,
    model: String,
    reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSettings {
    pub model: String,
    pub effort: Option<Effort>,
}

#[derive(Deserialize)]
struct TurnResponse {
    turn: Id,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitializeResponse {
    user_agent: String,
}

pub fn thread_started(
    result: Value,
) -> serde_json::Result<(ThreadId, ThreadSettings)> {
    let r = serde_json::from_value::<ThreadResponse>(result)?;
    Ok((
        ThreadId(r.thread.id),
        ThreadSettings {
            model: r.model,
            effort: r.reasoning_effort.as_deref().and_then(Effort::parse),
        },
    ))
}

pub fn turn_id(result: Value) -> serde_json::Result<TurnId> {
    let r = serde_json::from_value::<TurnResponse>(result)?;
    Ok(TurnId(r.turn.id))
}

pub fn user_agent(result: Value) -> serde_json::Result<String> {
    let r = serde_json::from_value::<InitializeResponse>(result)?;
    Ok(r.user_agent)
}

pub enum Outbound {
    Request { id: i64, call: Call },
    Initialized,
    Answer { rpc_id: RequestId, result: Value },
    Reject { rpc_id: RequestId, message: String },
}

#[derive(Debug)]
pub enum AnswerError {
    NotApplicable,
    Encode(serde_json::Error),
}

#[derive(Serialize)]
struct PermissionGrant {
    permissions: Value,
    scope: GrantScope,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum GrantScope {
    Turn,
    Session,
}

#[derive(Serialize)]
struct PlainAnswer {
    decision: PlainDecision,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum PlainDecision {
    Accept,
    AcceptForSession,
    Decline,
}

pub fn answer(
    shape: &AnswerShape,
    decision: Decision,
) -> Result<Value, AnswerError> {
    match (shape, decision) {
        (AnswerShape::UserInput(ids), Decision::Answer(answers))
            if ids.len() == answers.len() =>
        {
            encoded(UserInputAnswer {
                answers: ids
                    .iter()
                    .cloned()
                    .zip(answers)
                    .map(|(id, answer)| {
                        (id, QuestionAnswer { answers: answer.0 })
                    })
                    .collect(),
            })
        }
        (AnswerShape::UserInput(_), _)
        | (AnswerShape::Permissions(_), Decision::Answer(_)) => {
            Err(AnswerError::NotApplicable)
        }
        (AnswerShape::Command | AnswerShape::FileChange, chosen) => {
            encoded(PlainAnswer {
                decision: plain(&chosen)?,
            })
        }
        (AnswerShape::Permissions(requested), Decision::Accept) => {
            encoded(PermissionGrant {
                permissions: requested.clone(),
                scope: GrantScope::Turn,
            })
        }
        (AnswerShape::Permissions(requested), Decision::AcceptForSession) => {
            encoded(PermissionGrant {
                permissions: requested.clone(),
                scope: GrantScope::Session,
            })
        }
        (AnswerShape::Permissions(_), Decision::Decline) => {
            encoded(NoPermissions {
                permissions: Value::Object(serde_json::Map::new()),
            })
        }
    }
}

const fn plain(decision: &Decision) -> Result<PlainDecision, AnswerError> {
    match decision {
        Decision::Accept => Ok(PlainDecision::Accept),
        Decision::AcceptForSession => Ok(PlainDecision::AcceptForSession),
        Decision::Decline => Ok(PlainDecision::Decline),
        Decision::Answer(_) => Err(AnswerError::NotApplicable),
    }
}

#[derive(Serialize)]
struct UserInputAnswer {
    answers: BTreeMap<String, QuestionAnswer>,
}

#[derive(Serialize)]
struct QuestionAnswer {
    answers: Vec<String>,
}

#[derive(Serialize)]
struct NoPermissions {
    permissions: Value,
}

fn encoded<T: Serialize>(answer: T) -> Result<Value, AnswerError> {
    serde_json::to_value(answer).map_err(AnswerError::Encode)
}

const METHOD_NOT_FOUND: i64 = 32_601_i64.wrapping_neg();

#[derive(Serialize, Deserialize)]
struct RpcError {
    code: i64,
    message: String,
}

pub fn encode(msg: Outbound) -> serde_json::Result<String> {
    serde_json::to_string(&match msg {
        Outbound::Request { id, call } => json!({
            "id": id, "method": call.method(), "params": call.params(),
        }),
        Outbound::Initialized => json!({"method": "initialized"}),
        Outbound::Answer { rpc_id, result } => {
            json!({"id": rpc_id, "result": result})
        }
        Outbound::Reject { rpc_id, message } => json!({
            "error": {"code": METHOD_NOT_FOUND, "message": message}, "id": rpc_id,
        }),
    })
}

#[cfg(test)]
mod tests;
