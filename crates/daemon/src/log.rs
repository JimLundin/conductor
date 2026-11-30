use crate::storage::{self, Storage};
use redb::WriteTransaction;
use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::path::Path;

use home::Home;
use host::log::{Effect as Logged, FreshRequest};
use host::log::{Event, HostSeq};
use host::registry::{Catalog, Instances};
use host::session::{EventKind, SessionId};
use iroh::protocol::Router;
use link::CommandId;
use link::log::{Begun, Completion, Effect, Kind, Lease, Log as Core};
use link::{CommandResult, Subscribe, Welcome};
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::Stopped;

pub struct TransportStopped(());

impl TransportStopped {
    pub async fn stop(
        router: Router,
    ) -> (Self, Result<(), n0_future::task::JoinError>) {
        let stopped = router.shutdown().await;
        drop(router);
        (Self(()), stopped)
    }
}

const LIVE_BUFFER: usize = 1024;

#[derive(Debug)]
pub struct Subscription {
    pub replay: Vec<Event>,
    pub live: broadcast::Receiver<Event>,
}

#[derive(Debug, Clone)]
pub struct Log {
    inbox: mpsc::Sender<LogMsg>,
}

struct CommandStart {
    key: CommandId,
    kind: Kind,
    reply: oneshot::Sender<BeginCommand>,
}

pub enum BeginCommand {
    Cached(CommandResult),
    Execute(CommandLease),
}

pub struct CommandLease {
    log: Log,
    key: CommandId,
    finishing: bool,
}

impl CommandLease {
    pub(crate) async fn finish(
        mut self,
        completion: impl Into<Completion>,
    ) -> Result<(), Stopped> {
        let (reply, answer) = oneshot::channel();
        self.log
            .inbox
            .send(LogMsg::Finish {
                key: self.key,
                completion: completion.into(),
                reply,
            })
            .await
            .map_err(|_| Stopped {})?;
        self.finishing = true;
        answer.await.map_err(|_| Stopped {})
    }
}

impl Drop for CommandLease {
    fn drop(&mut self) {
        if !self.finishing {
            self.log.abort(self.key);
        }
    }
}

enum LogMsg {
    Shutdown {
        reply: oneshot::Sender<()>,
    },
    Abort(CommandId),
    Begin(CommandStart),
    Finish {
        key: CommandId,
        completion: Completion,
        reply: oneshot::Sender<()>,
    },
    Conversation {
        session: SessionId,
        id: String,
        reply: oneshot::Sender<()>,
    },
    History {
        reply: oneshot::Sender<Vec<Event>>,
    },
    RunningSessions(oneshot::Sender<std::collections::BTreeSet<SessionId>>),
    CurrentHistory {
        session: SessionId,
        reply: oneshot::Sender<Vec<Event>>,
    },
    SavedConversation {
        session: SessionId,
        reply: oneshot::Sender<Option<String>>,
    },
    Append {
        session: SessionId,
        kind: EventKind,
        reply: oneshot::Sender<Event>,
    },
    Barrier {
        reply: oneshot::Sender<()>,
    },
    Welcome {
        instances: Instances,
        catalog: Catalog,
        home: Option<Home>,
        reply: oneshot::Sender<Welcome>,
    },
    Follow(Follow),
}

enum Follow {
    Requests(oneshot::Sender<broadcast::Receiver<FreshRequest>>),
    Subscribe {
        after: HostSeq,
        reply: oneshot::Sender<Subscription>,
    },
    Resume {
        subscribe: Subscribe,
        reply: oneshot::Sender<Option<Subscription>>,
    },
}

struct LogActor {
    inbox: mpsc::WeakSender<LogMsg>,
    core: Core,
    transaction: Option<WriteTransaction>,
    storage: Option<Storage>,
    begins: HashMap<Lease, oneshot::Sender<BeginCommand>>,
    finishes: HashMap<Lease, oneshot::Sender<()>>,
    live: broadcast::Sender<Event>,
    requests: broadcast::Sender<FreshRequest>,
}

impl Drop for LogActor {
    fn drop(&mut self) {
        drop(self.transaction.take());
    }
}

impl Log {
    fn abort(&self, key: CommandId) {
        match self.inbox.try_send(LogMsg::Abort(key)) {
            Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
            Err(mpsc::error::TrySendError::Full(msg)) => {
                if let Ok(_runtime) = tokio::runtime::Handle::try_current() {
                    let inbox = self.inbox.clone();
                    tokio::spawn(async move {
                        let _ = inbox.send(msg).await;
                    });
                }
            }
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn spawn(name: String, epoch: host::log::Epoch) -> Self {
        Self::start(Core::new(name, epoch, Vec::new()), None)
    }

    #[cfg(test)]
    pub(crate) fn observe_history_reads(
        &self,
    ) -> (Self, tokio::sync::watch::Receiver<usize>) {
        let (count, reads) = tokio::sync::watch::channel(0);
        let (inbox, mut messages) = mpsc::channel(64);
        let log = self.clone();
        tokio::spawn(async move {
            while let Some(message) = messages.recv().await {
                if matches!(message, LogMsg::History { .. }) {
                    count.send_modify(|reads| *reads += 1);
                }
                if log.inbox.send(message).await.is_err() {
                    break;
                }
            }
        });
        (Self { inbox }, reads)
    }

    pub fn open(name: String, path: &Path) -> anyhow::Result<Self> {
        let storage = Storage::open(path)?;
        let core = Core::new(name, storage.epoch()?, storage.events()?);
        Ok(Self::start(core, Some(storage)))
    }

    fn start(core: Core, storage: Option<Storage>) -> Self {
        let (inbox, messages) = mpsc::channel(64);
        let (live, _) = broadcast::channel(LIVE_BUFFER);
        let (requests, _) = broadcast::channel(LIVE_BUFFER);
        let actor = LogActor {
            inbox: inbox.downgrade(),
            core,
            transaction: None,
            storage,
            begins: HashMap::new(),
            finishes: HashMap::new(),
            live,
            requests,
        };
        tokio::spawn(actor.run(messages));
        Self { inbox }
    }

    pub async fn append(
        &self,
        session: SessionId,
        kind: EventKind,
    ) -> Result<(), Stopped> {
        let _ = self.record(session, kind).await?;
        Ok(())
    }

    pub(crate) async fn record(
        &self,
        session: SessionId,
        kind: EventKind,
    ) -> Result<Event, Stopped> {
        self.ask(|reply| LogMsg::Append {
            session,
            kind,
            reply,
        })
        .await
    }

    pub(crate) async fn barrier(&self) -> Result<(), Stopped> {
        self.ask(|reply| LogMsg::Barrier { reply }).await
    }

    pub(crate) async fn begin(
        &self,
        key: CommandId,
        kind: Kind,
    ) -> Result<BeginCommand, Stopped> {
        self.ask(|reply| LogMsg::Begin(CommandStart { key, kind, reply }))
            .await
    }

    pub(crate) async fn conversation(
        &self,
        session: SessionId,
        id: String,
    ) -> Result<(), Stopped> {
        self.ask(|reply| LogMsg::Conversation { session, id, reply })
            .await
    }

    pub(crate) async fn history(&self) -> Result<Vec<Event>, Stopped> {
        self.ask(|reply| LogMsg::History { reply }).await
    }

    pub(crate) async fn running_sessions(
        &self,
    ) -> Result<std::collections::BTreeSet<SessionId>, Stopped> {
        self.ask(LogMsg::RunningSessions).await
    }

    pub(crate) async fn finish_history(
        &self,
        session: SessionId,
    ) -> Result<Vec<Event>, Stopped> {
        self.ask(|reply| LogMsg::CurrentHistory { session, reply })
            .await
    }

    pub(crate) async fn saved_conversation(
        &self,
        session: SessionId,
    ) -> Result<Option<String>, Stopped> {
        self.ask(|reply| LogMsg::SavedConversation { session, reply })
            .await
    }

    pub async fn stopped(&self) {
        self.inbox.closed().await;
    }

    pub async fn shutdown(
        &self,
        _transport: TransportStopped,
    ) -> Result<(), Stopped> {
        self.ask(|reply| LogMsg::Shutdown { reply }).await
    }

    pub async fn welcome(
        &self,
        instances: Instances,
        catalog: Catalog,
        home: Option<Home>,
    ) -> Result<Welcome, Stopped> {
        self.ask(|reply| LogMsg::Welcome {
            instances,
            catalog,
            home,
            reply,
        })
        .await
    }

    pub(crate) async fn follow_requests(
        &self,
    ) -> Result<broadcast::Receiver<FreshRequest>, Stopped> {
        self.ask(|reply| LogMsg::Follow(Follow::Requests(reply)))
            .await
    }

    pub async fn subscribe(
        &self,
        after: HostSeq,
    ) -> Result<Subscription, Stopped> {
        self.ask(|reply| LogMsg::Follow(Follow::Subscribe { after, reply }))
            .await
    }

    pub async fn resume(
        &self,
        subscribe: Subscribe,
    ) -> Result<Option<Subscription>, Stopped> {
        self.ask(|reply| LogMsg::Follow(Follow::Resume { subscribe, reply }))
            .await
    }

    async fn ask<T>(
        &self,
        build: impl FnOnce(oneshot::Sender<T>) -> LogMsg,
    ) -> Result<T, Stopped> {
        crate::ask(&self.inbox, build).await
    }
}

impl LogActor {
    async fn run(
        mut self,
        mut messages: mpsc::Receiver<LogMsg>,
    ) -> Result<Infallible, Stopped> {
        loop {
            let msg = messages.recv().await.ok_or(Stopped {})?;
            match msg {
                LogMsg::Shutdown { reply } => {
                    drop(self);
                    drop(messages);
                    let _ = reply.send(());
                    return Err(Stopped {});
                }
                other => self.on(other).map_err(|err| {
                    tracing::error!(%err, "durable log stopped");
                    Stopped {}
                })?,
            }
        }
    }

    fn on(&mut self, msg: LogMsg) -> anyhow::Result<()> {
        match msg {
            LogMsg::Barrier { reply } => {
                let effects = self.core.barrier();
                self.perform(effects)?;
                let _ = reply.send(());
            }
            LogMsg::Shutdown { reply } => {
                let _ = reply.send(());
            }
            LogMsg::Abort(key) => self.perform(self.core.abort(key))?,
            LogMsg::Begin(start) => {
                let (lease, effects) = self.core.begin(start.key, start.kind);
                self.begins.insert(lease, start.reply);
                self.perform(effects)?;
            }
            LogMsg::Finish {
                key,
                completion,
                reply,
            } => {
                let (lease, effects) = self.core.finish(key, completion);
                self.finishes.insert(lease, reply);
                self.perform(effects)?;
            }
            LogMsg::History { reply } => {
                let _ = reply.send(self.core.history().to_vec());
            }
            LogMsg::RunningSessions(reply) => {
                let _ = reply.send(self.core.running_sessions());
            }
            LogMsg::CurrentHistory { session, reply } => {
                let _ = reply.send(self.core.current_history(session));
            }
            LogMsg::SavedConversation { session, reply } => {
                let value = self
                    .storage
                    .as_ref()
                    .map(|storage| storage.conversation(session))
                    .transpose()?
                    .flatten();
                let _ = reply.send(value);
            }
            LogMsg::Conversation { session, id, reply } => {
                self.perform(self.core.conversation(session, id))?;
                let _ = reply.send(());
            }
            LogMsg::Append {
                session,
                kind,
                reply,
            } => {
                let (event, effects) = self.core.append(session, kind);
                self.perform(effects)?;
                let _ = reply.send(event);
            }
            LogMsg::Welcome {
                instances,
                catalog,
                home,
                reply,
            } => {
                let _ = reply.send(self.core.welcome(instances, catalog, home));
            }
            LogMsg::Follow(follow) => self.follow(follow),
        }
        Ok(())
    }

    fn follow(&self, follow: Follow) {
        match follow {
            Follow::Requests(reply) => {
                let _ = reply.send(self.requests.subscribe());
            }
            Follow::Subscribe { after, reply } => {
                let _ = reply.send(self.with_live(self.core.replay(after)));
            }
            Follow::Resume { subscribe, reply } => {
                let resumed = self.core.resume(&subscribe);
                let _ =
                    reply.send(resumed.map(|events| self.with_live(events)));
            }
        }
    }

    fn with_live(&self, replay: Vec<Event>) -> Subscription {
        Subscription {
            live: self.live.subscribe(),
            replay,
        }
    }

    fn perform(&mut self, effects: Vec<Effect>) -> anyhow::Result<()> {
        let mut pending = VecDeque::from(effects);
        while let Some(effect) = pending.pop_front() {
            self.effect(effect, &mut pending)?;
        }
        Ok(())
    }

    fn effect(
        &mut self,
        effect: Effect,
        pending: &mut VecDeque<Effect>,
    ) -> anyhow::Result<()> {
        match effect {
            Effect::Log(logged) => self.logged(logged)?,
            Effect::Receipt(key, result) => {
                let _ = self
                    .transaction
                    .as_ref()
                    .map(|transaction| {
                        storage::store_receipt(transaction, key, &result)
                    })
                    .transpose()?;
            }
            Effect::Lookup(key) => {
                let found = self
                    .storage
                    .as_ref()
                    .map(|storage| storage.receipt(key))
                    .transpose()?
                    .flatten();
                for effect in self.core.receipt(found).into_iter().rev() {
                    pending.push_front(effect);
                }
            }
            Effect::Begun(lease, begun) => self.answer(lease, begun)?,
            Effect::Finished(lease) => {
                let _ =
                    self.finishes.remove(&lease).map(|reply| reply.send(()));
            }
            Effect::Stop => return Err(Stopped {}.into()),
        }
        Ok(())
    }

    fn logged(&mut self, effect: Logged) -> anyhow::Result<()> {
        match effect {
            Logged::Open => {
                self.transaction =
                    self.storage.as_ref().map(Storage::begin).transpose()?;
            }
            Logged::Store(write) => {
                let _ = self
                    .transaction
                    .as_ref()
                    .map(|transaction| storage::write(transaction, &write))
                    .transpose()?;
            }
            Logged::Commit => {
                let _ = self
                    .transaction
                    .take()
                    .map(WriteTransaction::commit)
                    .transpose()?;
            }
            Logged::Publish(event) => {
                let _ = self.live.send(event);
            }
            Logged::RequestOpened(request) => {
                let _ = self.requests.send(request);
            }
        }
        Ok(())
    }

    fn answer(&mut self, lease: Lease, begun: Begun) -> anyhow::Result<()> {
        let answer = match begun {
            Begun::Cached(result) => BeginCommand::Cached(result),
            Begun::Execute(key) => {
                let inbox = self.inbox.upgrade().ok_or(Stopped {})?;
                BeginCommand::Execute(CommandLease {
                    finishing: false,
                    log: Log { inbox },
                    key,
                })
            }
        };
        if let Some(reply) = self.begins.remove(&lease) {
            let _ = reply.send(answer);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod durability_tests;
