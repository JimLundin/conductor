use agents::{
    CloseReason, Decision as Chosen, Output, ToolCallId, ToolKind, ToolPhase,
};
use agents::{
    NativeRequest, NativeTurn, Note, Reply, Step, reasoning, reasoning_delta,
};

use crate::prelude::*;
use crate::{ApprovalKind, CodexEvent, Decision, PermissionAsk, ThreadEvent};

const SECRET_DECLINED: &str = "Codex asked for an answer it would keep secret. Conductor can't keep answers secret, so it declined the question.";

#[must_use]
pub fn codex_steps(event: CodexEvent) -> Vec<Step> {
    match event {
        CodexEvent::Thread {
            event: thread_event,
            ..
        } => codex_thread_steps(thread_event),
        CodexEvent::Exited { status } => {
            Vec::from([Step::Closed(CloseReason::Exited {
                status: status.describe(),
            })])
        }
        CodexEvent::Unknown(_) => Vec::new(),
    }
}

#[must_use]
pub fn codex_note(event: &CodexEvent) -> Option<Note> {
    match event {
        CodexEvent::Unknown(_) => Some(Note::unmapped(
            crate::PROVIDER,
            String::from("unknown"),
            None,
        )),
        CodexEvent::Thread {
            thread,
            event: ThreadEvent::SettingsChanged(settings),
        } => Some(Note::ThreadSettings {
            provider: crate::PROVIDER,
            thread: thread.0.clone(),
            settings: format!("{settings:?}"),
        }),
        CodexEvent::Thread {
            thread,
            event: ThreadEvent::Unknown(_),
        } => Some(Note::unmapped(
            crate::PROVIDER,
            String::from("unknown"),
            Some(thread.0.clone()),
        )),
        CodexEvent::Thread { .. } | CodexEvent::Exited { .. } => None,
    }
}

pub fn codex_thread_steps(event: ThreadEvent) -> Vec<Step> {
    match event {
        ThreadEvent::TurnStarted { turn } => {
            Vec::from([Step::TurnStarted(NativeTurn(turn.0))])
        }
        ThreadEvent::AgentDelta { text, .. } => {
            Vec::from([Step::Emit(Output::AssistantDelta { text })])
        }
        ThreadEvent::AgentMessage { text, .. } => {
            Vec::from([Step::Emit(Output::AssistantMessage { text })])
        }
        ThreadEvent::ReasoningDelta { text, .. } => {
            reasoning_delta(text).into_iter().collect()
        }
        ThreadEvent::Reasoning { text, .. } => {
            reasoning(text).into_iter().collect()
        }
        ThreadEvent::ToolCall {
            call,
            phase: ToolPhase::Started { tool },
            ..
        } => Vec::from([Step::Emit(Output::ToolCall {
            call,
            phase: ToolPhase::Started { tool },
        })]),
        ThreadEvent::ToolCall {
            call,
            phase: ToolPhase::Finished { outcome },
            ..
        } => Vec::from([Step::ToolFinished { call, outcome }]),
        ThreadEvent::ApprovalRequested { id, item, kind, .. } => {
            Vec::from([approval_step(
                NativeRequest(id.0),
                ToolCallId(item),
                kind,
            )])
        }
        ThreadEvent::ApprovalCancelled { id } => {
            Vec::from([Step::Withdraw(NativeRequest(id.0))])
        }
        ThreadEvent::SecretQuestionDeclined { .. } => {
            Vec::from([Step::Emit(Output::Error {
                message: String::from(SECRET_DECLINED),
            })])
        }
        ThreadEvent::TurnCompleted { outcome, .. } => {
            Vec::from([Step::TurnEnded(outcome)])
        }
        ThreadEvent::PlanUpdated { steps, .. } => {
            Vec::from([Step::Checklist(steps)])
        }
        ThreadEvent::Started
        | ThreadEvent::Child(_)
        | ThreadEvent::SettingsChanged(_)
        | ThreadEvent::Unknown(_) => Vec::new(),
    }
}

fn approval_step(
    native: NativeRequest,
    call: ToolCallId,
    kind: ApprovalKind,
) -> Step {
    match kind {
        ApprovalKind::Command {
            command: asked,
            reason,
            ..
        } => {
            let command = asked.unwrap_or_default();
            Step::Open {
                agent: None,
                native,
                call,
                tool: ToolKind::Command {
                    command: command.clone(),
                },
                reason,
                for_session: Some(command),
            }
        }
        ApprovalKind::FileChange { reason } => Step::Open {
            agent: None,
            native,
            call,
            tool: ToolKind::FileChange { files: Vec::new() },
            reason,
            for_session: None,
        },
        ApprovalKind::Permissions { reason, asks } => {
            let detail = asks
                .into_iter()
                .map(|ask| match ask {
                    PermissionAsk::Network => String::from("network access"),
                    PermissionAsk::Read(places) => {
                        format!("read {}", places.join(", "))
                    }
                    PermissionAsk::Write(places) => {
                        format!("write to {}", places.join(", "))
                    }
                })
                .collect::<Vec<String>>()
                .join("; ");
            Step::Open {
                agent: None,
                native,
                call,
                tool: ToolKind::Other {
                    name: String::from("permissions"),
                    detail: detail.clone(),
                },
                reason,
                for_session: Some(detail),
            }
        }
        ApprovalKind::UserInput { questions } => Step::Ask {
            agent: None,
            native,
            questions,
        },
    }
}

#[must_use]
pub fn codex_answer(reply: Reply) -> Decision {
    match reply {
        Reply::Decide(Chosen::Approve) => Decision::Accept,
        Reply::Decide(Chosen::ApproveForSession) => Decision::AcceptForSession,
        Reply::Decide(Chosen::Deny) => Decision::Decline,
        Reply::Answer(answers) => Decision::Answer(answers),
    }
}

#[cfg(test)]
mod tests;
