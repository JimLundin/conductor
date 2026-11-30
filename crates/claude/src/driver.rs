use core::convert::Infallible;
use core::fmt;

use agents::driver::{self, Command, FailureText};
use agents::{Exit, Note};
use serde_json::Value;

use crate::prelude::*;
use crate::{
    ClaudeEvent, ControlCall, Inbound, Open, Outbound, PermissionDecision,
    PermissionRequestId, encode, parse_line,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallRequest<R> {
    SendUser {
        text: String,
        reply: R,
    },
    Control {
        call: ControlCall,
        reply: R,
    },
    Respond {
        id: PermissionRequestId,
        decision: PermissionDecision,
        reply: R,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Then<R> {
    User(R),
    Control {
        request_id: String,
        call: ControlCall,
        reply: R,
    },
    Answer(R),
    Refusal {
        subtype: String,
    },
}

type After<S> = driver::After<S, Infallible>;
pub type Input<R, S, E> =
    driver::Input<CallRequest<R>, Then<R>, S, Infallible, E>;
pub type Effect<R, S, E> =
    driver::Effect<ClaudeEvent, R, S, Then<R>, Infallible, Failure<E>>;
pub type Failure<E> = driver::Failure<E, Problem>;

#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    Control { subtype: String, message: String },
    UnknownPermissionRequest(PermissionRequestId),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Control { subtype, message } => {
                write!(f, "claude rejected {subtype}: {message}")
            }
            Self::UnknownPermissionRequest(id) => {
                write!(f, "no open permission request with id {}", id.0)
            }
        }
    }
}

const FAILURE_TEXT: FailureText = FailureText {
    exited: "the claude process has exited",
    io: "claude i/o",
    json: "could not encode a message for claude",
};

#[derive(Debug, Clone, PartialEq)]
pub struct Session<R> {
    exited: Option<Exit>,
    pending: BTreeMap<String, (ControlCall, R)>,
    open: BTreeMap<PermissionRequestId, Open>,
    next_request: u64,
    subagents: BTreeMap<String, String>,
    subagent_tools: BTreeMap<String, String>,
}

impl<R> Default for Session<R> {
    fn default() -> Self {
        Self {
            exited: None,
            pending: BTreeMap::new(),
            open: BTreeMap::new(),
            next_request: 0,
            subagents: BTreeMap::new(),
            subagent_tools: BTreeMap::new(),
        }
    }
}

impl<R> Session<R> {
    pub fn step<S, E: fmt::Display>(
        &mut self,
        input: Input<R, S, E>,
    ) -> Vec<Effect<R, S, E>> {
        match input {
            Input::Read(Ok(Some(line))) => self.line(&line),
            Input::Read(Ok(None)) => self.stop(After::Nothing),
            Input::Read(Err(error)) => {
                let mut effects = Vec::from([Effect::Log(Note::Unreadable {
                    provider: crate::PROVIDER,
                    error,
                })]);
                effects.extend(self.stop(After::Nothing));
                effects
            }
            Input::Command(Command::Call(call)) => self.command(call),
            Input::Command(Command::Shutdown(waiter)) => {
                self.stop(After::Shutdown(waiter))
            }
            Input::Closed => self.stop(After::End),
            Input::Wrote { then, outcome } => self.wrote(then, outcome),
            Input::Stopped { exit, then, .. } => self.stopped(&exit, then),
        }
    }

    fn line<S, E: fmt::Display>(&mut self, line: &str) -> Vec<Effect<R, S, E>> {
        match parse_line(line) {
            Ok(inbound) => self.inbound(inbound),
            Err(error) => Vec::from([Effect::Log(Note::NotJson {
                provider: crate::PROVIDER,
                error: error.to_string(),
            })]),
        }
    }

    fn inbound<S, E: fmt::Display>(
        &mut self,
        inbound: Inbound,
    ) -> Vec<Effect<R, S, E>> {
        match inbound {
            Inbound::Event(received) => {
                Vec::from([Effect::Emit(self.event(received))])
            }
            Inbound::Permission {
                id,
                open,
                parent_tool_use_id,
                mut event,
            } => {
                self.open.insert(id, open);
                if let ClaudeEvent::PermissionRequested {
                    agent,
                    tool_use_id,
                    ..
                }
                | ClaudeEvent::QuestionAsked {
                    agent, tool_use_id, ..
                } = &mut event
                {
                    *agent = parent_tool_use_id
                        .as_ref()
                        .and_then(|call| self.subagents.get(call))
                        .or_else(|| self.subagent_tools.get(tool_use_id))
                        .cloned();
                }
                Vec::from([Effect::Emit(event)])
            }
            Inbound::ControlResponse {
                request_id,
                outcome,
            } => self.answered(&request_id, outcome),
            Inbound::UnsupportedControlRequest {
                request_id,
                subtype,
            } => {
                let message =
                    format!("unsupported control request subtype: {subtype}");
                let mut effects = Vec::from([Effect::Log(Note::Unsupported {
                    provider: crate::PROVIDER,
                    request: subtype.clone(),
                })]);
                effects.extend(self.write(
                    Outbound::ControlError {
                        request_id,
                        message,
                    },
                    Then::Refusal { subtype },
                ));
                effects
            }
        }
    }

    fn event(&mut self, received: ClaudeEvent) -> ClaudeEvent {
        match received {
            ClaudeEvent::PermissionCancelled { id } => {
                self.open.remove(&id);
                ClaudeEvent::PermissionCancelled { id }
            }
            ClaudeEvent::SubagentStarted {
                agent,
                tool_use_id,
                description,
                kind,
            } => {
                self.subagents.insert(tool_use_id.clone(), agent.clone());
                ClaudeEvent::SubagentStarted {
                    agent,
                    tool_use_id,
                    description,
                    kind,
                }
            }
            ClaudeEvent::UnidentifiedSubagentMessage {
                parent,
                role,
                content,
            } => self
                .subagents
                .get(&parent)
                .cloned()
                .map_or(ClaudeEvent::Unknown(Value::Null), |agent| {
                    self.child_message(agent, role, content)
                }),
            ClaudeEvent::SubagentMessage {
                agent,
                role,
                content,
            } => self.child_message(agent, role, content),
            ClaudeEvent::SubagentEnded { agent, .. }
                if !self.subagents.values().any(|known| known == &agent) =>
            {
                ClaudeEvent::Unknown(Value::String(format!(
                    "task_notification for task {agent}, which is no sub-agent"
                )))
            }
            other => other,
        }
    }

    fn child_message(
        &mut self,
        agent: String,
        role: crate::Role,
        content: Vec<crate::Block>,
    ) -> ClaudeEvent {
        for block in &content {
            match block {
                crate::Block::ToolUse { id, .. } => {
                    self.subagent_tools.insert(id.clone(), agent.clone());
                }
                crate::Block::ToolResult { tool_use_id, .. } => {
                    self.subagent_tools.remove(tool_use_id);
                }
                _ => {}
            }
        }
        ClaudeEvent::SubagentMessage {
            agent,
            role,
            content,
        }
    }

    fn answered<S, E>(
        &mut self,
        request_id: &str,
        outcome: Result<Value, String>,
    ) -> Vec<Effect<R, S, E>> {
        self.pending.remove(request_id).map_or_else(
            || {
                Vec::from([Effect::Log(Note::UnknownResponse {
                    provider: crate::PROVIDER,
                    request: request_id.to_owned(),
                })])
            },
            |(call, reply)| {
                Vec::from([Effect::Reply(
                    reply,
                    outcome.map_err(|message| {
                        Failure::Protocol(Problem::Control {
                            subtype: String::from(call.subtype()),
                            message,
                        })
                    }),
                )])
            },
        )
    }

    fn command<S, E: fmt::Display>(
        &mut self,
        command: CallRequest<R>,
    ) -> Vec<Effect<R, S, E>> {
        match command {
            CallRequest::SendUser { text, reply } => {
                self.write(Outbound::User(text), Then::User(reply))
            }
            CallRequest::Control { call, reply } => {
                self.next_request = self.next_request.saturating_add(1);
                let request_id = format!("req_{}", self.next_request);
                self.write(
                    Outbound::Control {
                        request_id: request_id.clone(),
                        call,
                    },
                    Then::Control {
                        request_id,
                        call,
                        reply,
                    },
                )
            }
            CallRequest::Respond {
                id,
                decision,
                reply,
            } => match self.open.get(&id) {
                None => Vec::from([Effect::Reply(
                    reply,
                    Err(Failure::Protocol(Problem::UnknownPermissionRequest(
                        id,
                    ))),
                )]),
                Some(open) => {
                    let effects = self.write(
                        Outbound::Permission {
                            id: id.clone(),
                            decision,
                            open: open.clone(),
                        },
                        Then::Answer(reply),
                    );
                    if matches!(effects.as_slice(), [Effect::Write { .. }]) {
                        self.open.remove(&id);
                    }
                    effects
                }
            },
        }
    }

    fn write<S, E: fmt::Display>(
        &self,
        msg: Outbound,
        then: Then<R>,
    ) -> Vec<Effect<R, S, E>> {
        match (&self.exited, encode(msg)) {
            (Some(_), _) => failed(then, Failure::Exited),
            (None, Ok(line)) => Vec::from([Effect::Write { line, then }]),
            (None, Err(error)) => failed(then, Failure::Json(error)),
        }
    }

    fn wrote<S, E: fmt::Display>(
        &mut self,
        then: Then<R>,
        outcome: Result<(), E>,
    ) -> Vec<Effect<R, S, E>> {
        match (then, outcome) {
            (Then::User(reply) | Then::Answer(reply), Ok(())) => {
                Vec::from([Effect::Reply(reply, Ok(Value::Null))])
            }
            (
                Then::Control {
                    request_id,
                    call,
                    reply,
                },
                Ok(()),
            ) => {
                self.pending.insert(request_id, (call, reply));
                Vec::new()
            }
            (Then::Refusal { .. }, Ok(())) => Vec::new(),
            (unwritten, Err(error)) => failed(unwritten, Failure::Io(error)),
        }
    }

    fn stop<S, E>(&self, then: After<S>) -> Vec<Effect<R, S, E>> {
        then.stop(self.exited.as_ref())
            .into_iter()
            .flatten()
            .collect()
    }

    fn stopped<S, E>(
        &mut self,
        exit: &Exit,
        then: After<S>,
    ) -> Vec<Effect<R, S, E>> {
        self.exited = Some(exit.clone());
        self.open.clear();
        let pending = core::mem::take(&mut self.pending);
        pending
            .into_values()
            .map(|(_, reply)| Effect::Reply(reply, Err(Failure::Exited)))
            .chain([Effect::Emit(ClaudeEvent::Exited {
                status: exit.clone(),
            })])
            .chain(then.complete(exit).into_iter().flatten())
            .collect()
    }
}

fn failed<R, S, E: fmt::Display>(
    then: Then<R>,
    failure: Failure<E>,
) -> Vec<Effect<R, S, E>> {
    match then {
        Then::User(reply)
        | Then::Answer(reply)
        | Then::Control { reply, .. } => {
            Vec::from([Effect::Reply(reply, Err(failure))])
        }
        Then::Refusal { subtype } => {
            Vec::from([Effect::Log(Note::Unwritten {
                provider: crate::PROVIDER,
                writing: format!("refusing {subtype}"),
                error: failure.describe(&FAILURE_TEXT),
            })])
        }
    }
}

#[cfg(test)]
mod tests;
