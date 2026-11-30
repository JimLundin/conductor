use agents::{
    ClientName, CloseReason, Decision, Output, SubagentId, ToolCallId,
    ToolPhase,
};
use agents::{
    NativeRequest, NativeTurn, Reply, Step, reasoning, reasoning_delta,
};

use crate::prelude::*;
use crate::{ASK_USER_QUESTION, Block, ClaudeEvent, PermissionDecision, Role};

#[must_use]
pub fn claude_steps(event: ClaudeEvent) -> Vec<Step> {
    match event {
        ClaudeEvent::TurnStarted { session_id } => {
            Vec::from([Step::TurnStarted(NativeTurn(session_id.0))])
        }
        ClaudeEvent::Message { role, content, .. } => content
            .into_iter()
            .filter_map(|block| claude_block(role, block))
            .collect(),
        ClaudeEvent::StreamDelta { text } => {
            Vec::from([Step::Emit(Output::AssistantDelta { text })])
        }
        ClaudeEvent::ThinkingDelta { text } => {
            reasoning_delta(text).into_iter().collect()
        }
        ClaudeEvent::PermissionRequested {
            agent,
            id,
            tool,
            tool_name: _,
            tool_use_id,
            for_session,
        } => Vec::from([Step::Open {
            agent: agent.map(SubagentId),
            native: NativeRequest(id.0),
            call: ToolCallId(tool_use_id),
            tool,
            reason: None,
            for_session,
        }]),
        ClaudeEvent::QuestionAsked {
            agent,
            id,
            questions,
            ..
        } => Vec::from([Step::Ask {
            agent: agent.map(SubagentId),
            native: NativeRequest(id.0),
            questions,
        }]),
        ClaudeEvent::PermissionCancelled { id } => {
            Vec::from([Step::Withdraw(NativeRequest(id.0))])
        }
        ClaudeEvent::TurnFinished { outcome, .. } => {
            Vec::from([Step::TurnEnded(outcome)])
        }
        ClaudeEvent::SubagentStarted {
            agent,
            tool_use_id,
            description,
            kind,
        } => Vec::from([Step::SubagentStarted {
            agent: SubagentId(agent),
            call: ToolCallId(tool_use_id),
            description,
            kind,
        }]),
        ClaudeEvent::SubagentMessage {
            agent,
            role,
            content,
        } => content
            .into_iter()
            .filter_map(|block| claude_block(role, block))
            .filter_map(|step| step.for_subagent(SubagentId(agent.clone())))
            .collect(),
        ClaudeEvent::SubagentEnded {
            agent,
            outcome,
            summary,
        } => Vec::from([Step::SubagentEnded {
            agent: SubagentId(agent),
            outcome,
            summary,
        }]),
        ClaudeEvent::Exited { status } => {
            Vec::from([Step::Closed(CloseReason::Exited {
                status: status.describe(),
            })])
        }
        ClaudeEvent::Unknown(_)
        | ClaudeEvent::UnidentifiedSubagentMessage { .. } => Vec::new(),
    }
}

fn claude_block(role: Role, block: Block) -> Option<Step> {
    match (role, block) {
        (Role::Assistant, Block::Text(text)) => {
            Some(Step::Emit(Output::AssistantMessage { text }))
        }
        (Role::Assistant, Block::Thinking(text)) => reasoning(text),
        (Role::Assistant, Block::Checklist(steps)) => {
            Some(Step::Checklist(steps))
        }
        (Role::Assistant, Block::ToolUse { id, name, tool }) => {
            match name.as_str() {
                ASK_USER_QUESTION => None,
                _ => Some(Step::Emit(Output::ToolCall {
                    call: ToolCallId(id),
                    phase: ToolPhase::Started { tool },
                })),
            }
        }
        (
            Role::User,
            Block::ToolResult {
                tool_use_id,
                outcome,
                ..
            },
        ) => Some(Step::ToolFinished {
            call: ToolCallId(tool_use_id),
            outcome,
        }),
        (
            Role::User,
            Block::Text(_)
            | Block::ToolUse { .. }
            | Block::Thinking(_)
            | Block::Checklist(_),
        )
        | (Role::Assistant, Block::ToolResult { .. })
        | (_, Block::Other(_)) => None,
    }
}

#[must_use]
pub fn claude_answer(reply: Reply, by: &ClientName) -> PermissionDecision {
    match reply {
        Reply::Decide(Decision::Approve) => PermissionDecision::Allow,
        Reply::Decide(Decision::ApproveForSession) => {
            PermissionDecision::AllowForSession
        }
        Reply::Decide(Decision::Deny) => PermissionDecision::Deny {
            message: format!("Denied by {}", by.0),
        },
        Reply::Answer(answers) => PermissionDecision::Answer(answers),
    }
}

#[cfg(test)]
mod tests;
