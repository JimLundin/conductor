use core::fmt;

use agents::driver::{self, Command, FailureText};
use agents::{Exit, Note};
use serde_json::Value;

use crate::prelude::*;
use crate::protocol::ResponseError;
use crate::{
    AnswerError, AnswerShape, ApprovalId, Call, CodexEvent, Decision,
    INITIALIZE, Inbound, Outbound, RequestId, ThreadEvent, ThreadId, answer,
    encode, parse_line,
};

#[derive(Debug, Clone)]
pub enum CallRequest<R> {
    Request {
        call: Call,
        reply: R,
    },
    Respond {
        thread: ThreadId,
        id: ApprovalId,
        decision: Decision,
        reply: R,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Then<R> {
    Request { id: i64, method: String, reply: R },
    Answer(R),
    Logged(String),
}

type After<R, S, E> = driver::After<S, (R, E)>;
type Completion<R, S, E> = Result<Option<Effect<R, S, E>>, (R, E)>;
pub type Input<R, S, E> = driver::Input<CallRequest<R>, Then<R>, S, (R, E), E>;
pub type Effect<R, S, E> =
    driver::Effect<CodexEvent, R, S, Then<R>, (R, E), Failure<E>>;
pub type Failure<E> = driver::Failure<E, Problem>;

#[derive(Debug, PartialEq, Eq)]
pub enum Problem {
    Rpc {
        method: String,
        message: String,
    },
    MalformedResponse {
        method: String,
        detail: &'static str,
    },
    UnknownApproval(ApprovalId),
    DecisionNotApplicable(ApprovalId),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rpc { method, message } => {
                write!(f, "codex rejected {method}: {message}")
            }
            Self::MalformedResponse { method, detail } => {
                write!(f, "codex {method}: {detail}")
            }
            Self::UnknownApproval(id) => {
                write!(f, "no open approval with id {}", id.0)
            }
            Self::DecisionNotApplicable(id) => write!(
                f,
                "approval {} cannot be answered with that decision",
                id.0
            ),
        }
    }
}

const FAILURE_TEXT: FailureText = FailureText {
    exited: "the codex app-server has exited",
    io: "codex i/o",
    json: "could not encode or decode a codex message",
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Open {
    rpc_id: RequestId,
    thread: ThreadId,
    shape: AnswerShape,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server<R> {
    exited: Option<Exit>,
    refusal: Option<String>,
    pending: BTreeMap<i64, (String, R)>,
    open: BTreeMap<(ThreadId, ApprovalId), Open>,
    next_id: i64,
}

impl<R> Default for Server<R> {
    fn default() -> Self {
        Self {
            exited: None,
            refusal: None,
            pending: BTreeMap::new(),
            open: BTreeMap::new(),
            next_id: 0,
        }
    }
}

impl<R> Server<R> {
    pub fn step<S, E: fmt::Display>(
        &mut self,
        input: Input<R, S, E>,
    ) -> Vec<Effect<R, S, E>> {
        match input {
            Input::Read(Ok(Some(line))) => self.line(&line),
            Input::Read(Ok(None)) => self.stop(After::Nothing),
            Input::Read(Err(error)) => prepend_log(
                Note::Unreadable {
                    provider: crate::PROVIDER,
                    error,
                },
                self.stop(After::Nothing),
            ),
            Input::Command(Command::Call(call)) => self.command(call),
            Input::Command(Command::Shutdown(waiter)) => {
                self.stop(After::Shutdown(waiter))
            }
            Input::Closed => self.stop(After::End),
            Input::Wrote { then, outcome } => self.wrote(then, outcome),
            Input::Stopped { exit, stderr, then } => {
                self.stopped(&exit, stderr, then)
            }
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
            Inbound::Event(event) => Vec::from([Effect::Emit(event)]),
            Inbound::Response { id, outcome } => self.response(&id, outcome),
            Inbound::Approval {
                rpc_id,
                thread,
                shape,
                event,
            } => {
                self.open.insert(
                    (thread.clone(), ApprovalId::of(&rpc_id)),
                    Open {
                        rpc_id,
                        thread: thread.clone(),
                        shape,
                    },
                );
                Vec::from([Effect::Emit(CodexEvent::Thread { thread, event })])
            }
            Inbound::Resolved { thread, rpc_id } => {
                self.cancel_if_unanswered(thread, &rpc_id)
            }
            Inbound::Unsupported {
                rpc_id,
                method,
                event,
            } => {
                let message = format!("conductor does not handle {method}");
                prepend_log(
                    Note::Unsupported {
                        provider: crate::PROVIDER,
                        request: method.clone(),
                    },
                    self.reject(
                        rpc_id,
                        message,
                        format!("rejecting {method}"),
                        event,
                    ),
                )
            }
            Inbound::Declined { rpc_id, event } => prepend_log(
                Note::SecretDeclined {
                    provider: crate::PROVIDER,
                },
                self.reject(
                    rpc_id,
                    String::from("conductor does not take secret answers"),
                    String::from("declining a secret question"),
                    event,
                ),
            ),
        }
    }

    fn cancel_if_unanswered<S, E>(
        &mut self,
        thread: ThreadId,
        rpc_id: &RequestId,
    ) -> Vec<Effect<R, S, E>> {
        let id = ApprovalId::of(rpc_id);
        match self.open.remove(&(thread.clone(), id.clone())) {
            Some(_) => Vec::from([Effect::Emit(CodexEvent::Thread {
                thread,
                event: ThreadEvent::ApprovalCancelled { id },
            })]),
            None => Vec::new(),
        }
    }

    fn reject<S, E: fmt::Display>(
        &self,
        rpc_id: RequestId,
        message: String,
        context: String,
        event: CodexEvent,
    ) -> Vec<Effect<R, S, E>> {
        let mut effects = self
            .write(Outbound::Reject { rpc_id, message }, Then::Logged(context));
        effects.push(Effect::Emit(event));
        effects
    }

    fn response<S, E: fmt::Display>(
        &mut self,
        id: &RequestId,
        outcome: Result<Value, ResponseError>,
    ) -> Vec<Effect<R, S, E>> {
        let waiting = match id {
            RequestId::Integer(n) => self.pending.remove(n),
            RequestId::String(_) => None,
        };
        let Some((method, reply)) = waiting else {
            return Vec::from([Effect::Log(Note::UnknownResponse {
                provider: crate::PROVIDER,
                request: format!("{id:?}"),
            })]);
        };
        let initialized = match (method.as_str(), &outcome) {
            (INITIALIZE, Ok(_)) => self.write(
                Outbound::Initialized,
                Then::Logged(String::from("sending initialized")),
            ),
            _ => Vec::new(),
        };
        let replied = Effect::Reply(
            reply,
            outcome.map_err(|error| {
                Failure::Protocol(match error {
                    ResponseError::Rejected(message) => {
                        Problem::Rpc { method, message }
                    }
                    ResponseError::Malformed(detail) => {
                        Problem::MalformedResponse { method, detail }
                    }
                })
            }),
        );
        initialized.into_iter().chain([replied]).collect()
    }

    fn command<S, E: fmt::Display>(
        &mut self,
        command: CallRequest<R>,
    ) -> Vec<Effect<R, S, E>> {
        match command {
            CallRequest::Request { call, reply } => {
                self.next_id = self.next_id.saturating_add(1);
                let id = self.next_id;
                let method = String::from(call.method());
                self.write(
                    Outbound::Request { id, call },
                    Then::Request { id, method, reply },
                )
            }
            CallRequest::Respond {
                thread,
                id,
                decision,
                reply,
            } => match self.open.remove(&(thread, id.clone())) {
                None => Vec::from([Effect::Reply(
                    reply,
                    Err(Failure::Protocol(Problem::UnknownApproval(id))),
                )]),
                Some(open) => {
                    let answered = answer(&open.shape, decision);
                    self.answer_or_reopen(id, open, answered, reply)
                }
            },
        }
    }

    fn answer_or_reopen<S, E: fmt::Display>(
        &mut self,
        id: ApprovalId,
        open: Open,
        answered: Result<Value, AnswerError>,
        reply: R,
    ) -> Vec<Effect<R, S, E>> {
        match answered {
            Ok(result) => prepend_log(
                Note::Answering {
                    provider: crate::PROVIDER,
                    approval: id.0,
                    thread: open.thread.0,
                },
                self.write(
                    Outbound::Answer {
                        rpc_id: open.rpc_id,
                        result,
                    },
                    Then::Answer(reply),
                ),
            ),
            Err(AnswerError::NotApplicable) => {
                self.open.insert((open.thread.clone(), id.clone()), open);
                Vec::from([Effect::Reply(
                    reply,
                    Err(Failure::Protocol(Problem::DecisionNotApplicable(id))),
                )])
            }
            Err(AnswerError::Encode(error)) => {
                Vec::from([Effect::Reply(reply, Err(Failure::Json(error)))])
            }
        }
    }

    fn write<S, E: fmt::Display>(
        &self,
        msg: Outbound,
        then: Then<R>,
    ) -> Vec<Effect<R, S, E>> {
        match (&self.exited, encode(msg)) {
            (Some(_), _) => failed(then, self.exit_failure()),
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
            (Then::Request { id, method, reply }, Ok(())) => {
                self.pending.insert(id, (method, reply));
                Vec::new()
            }
            (Then::Request { reply, .. }, Err(error)) => {
                Vec::from([Effect::Stop(After::Protocol((reply, error)))])
            }
            (Then::Answer(reply), Ok(())) => {
                Vec::from([Effect::Reply(reply, Ok(Value::Null))])
            }
            (Then::Logged(_), Ok(())) => Vec::new(),
            (unwritten, Err(error)) => failed(unwritten, Failure::Io(error)),
        }
    }

    fn exit_failure<E>(&self) -> Failure<E> {
        self.refusal
            .clone()
            .map_or(Failure::Exited, Failure::Refused)
    }

    fn stop<S, E>(&self, then: After<R, S, E>) -> Vec<Effect<R, S, E>> {
        self.completed(then.stop(self.exited.as_ref()))
            .into_iter()
            .collect()
    }

    fn stopped<S, E>(
        &mut self,
        exit: &Exit,
        refusal: Option<String>,
        then: After<R, S, E>,
    ) -> Vec<Effect<R, S, E>> {
        self.exited = Some(exit.clone());
        self.refusal = refusal;
        self.open.clear();
        let pending = core::mem::take(&mut self.pending);
        pending
            .into_values()
            .map(|(_, reply)| Effect::Reply(reply, Err(self.exit_failure())))
            .chain([Effect::Emit(CodexEvent::Exited {
                status: exit.clone(),
            })])
            .chain(self.completed(then.complete(exit)))
            .collect()
    }

    fn completed<S, E>(
        &self,
        completion: Completion<R, S, E>,
    ) -> Option<Effect<R, S, E>> {
        match completion {
            Ok(effect) => effect,
            Err((reply, error)) => Some(Effect::Reply(
                reply,
                Err(self
                    .refusal
                    .clone()
                    .map_or(Failure::Io(error), Failure::Refused)),
            )),
        }
    }
}

fn failed<R, S, E: fmt::Display>(
    then: Then<R>,
    failure: Failure<E>,
) -> Vec<Effect<R, S, E>> {
    match then {
        Then::Request { reply, .. } | Then::Answer(reply) => {
            Vec::from([Effect::Reply(reply, Err(failure))])
        }
        Then::Logged(context) => Vec::from([Effect::Log(Note::Unwritten {
            provider: crate::PROVIDER,
            writing: context,
            error: failure.describe(&FAILURE_TEXT),
        })]),
    }
}

fn prepend_log<R, S, E>(
    note: Note,
    effects: Vec<Effect<R, S, E>>,
) -> Vec<Effect<R, S, E>> {
    core::iter::once(Effect::Log(note)).chain(effects).collect()
}

#[cfg(test)]
mod tests;
