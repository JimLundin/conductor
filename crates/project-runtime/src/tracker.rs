use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use home::backend::{Backends, Capability};
use home::canvas::{Broken, CanvasEntry, CanvasFile, CanvasKey, Held};
use home::flow::command::{Change, Mutation};
use home::flow::snapshot::Snapshot;
use home::issue::storage::ReadHome;
use home::issue::{
    IssueListing, IssueReading, IssueState, Lookup, ReadFailure, ReadMode,
};
use home::milestone::{Latest, Milestone, Record, membership};
use home::operations::Handle;
use home::project::Project;
use home::tracker::{self, Tracker};
use home::{IssueId, IssueKey, ProjectId};
use home_store::{
    CanvasStore, Kept, Memory, MilestoneStore, Putting, StoreError, Wrote,
};

use crate::issues::IssueCache;
use crate::milestones::MilestoneCache;
use crate::operations::Operations;
use crate::{IssueEdit, IssueTracker, Registration, Registry};

pub struct Reader {
    pub registration: Registration,
    pub tracker: Arc<dyn IssueTracker>,
}

pub trait Connector: Send + Sync {
    fn connect(&self) -> Result<Reader, ReadFailure>;
}

pub type Refreshing<'a> =
    Pin<Box<dyn Future<Output = Result<(), ReadFailure>> + Send + 'a>>;

pub trait TrackerStore: CanvasStore + Send + Sync {
    fn refresh<'a>(&'a self, listing: &'a IssueListing) -> Refreshing<'a>;

    fn refresh_issue<'a>(&'a self, issue: &'a IssueKey) -> Refreshing<'a>;
}

impl TrackerStore for Memory {
    fn refresh<'a>(&'a self, _: &'a IssueListing) -> Refreshing<'a> {
        Box::pin(async { Ok(()) })
    }

    fn refresh_issue<'a>(&'a self, _: &'a IssueKey) -> Refreshing<'a> {
        Box::pin(async { Ok(()) })
    }
}

pub struct Connection {
    pub canvases: Box<dyn TrackerStore>,
    pub milestones: Box<dyn MilestoneStore + Send + Sync>,
    pub connector: Arc<dyn Connector>,
}

pub type Connect = fn(&Path, &Snapshot, &Project) -> Result<Connection, String>;

struct Configured {
    name: String,
    backends: Backends,
    canvases: Box<dyn TrackerStore>,
    milestones: Box<dyn MilestoneStore + Send + Sync>,
    connector: Arc<dyn Connector>,
}

impl Configured {
    fn held(&self) -> Result<Held<CanvasKey>, String> {
        self.canvases
            .all()
            .map_err(|error| format!("the tracker of {}: {error}", self.name))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvases {
    pub held: Held<CanvasKey>,
    pub unavailable: Vec<String>,
}

enum Selected {
    Markdown,
    Configured(Box<Configured>),
    Unbuilt(String),
}

impl Selected {
    fn held(&self) -> Option<Result<Held<CanvasKey>, String>> {
        match self {
            Self::Markdown => None,
            Self::Configured(configured) => Some(configured.held()),
            Self::Unbuilt(reason) => Some(Err(reason.clone())),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub file: Option<String>,
    pub id: IssueId,
}

pub struct Trackers {
    data: PathBuf,
    markdown: Kept,
    connect: Connect,
    selected: BTreeMap<ProjectId, Selected>,
}

impl Trackers {
    #[must_use]
    pub const fn new(data: PathBuf, markdown: Kept, connect: Connect) -> Self {
        Self {
            data,
            markdown,
            connect,
            selected: BTreeMap::new(),
        }
    }

    pub fn follow(&mut self, home: &Snapshot) {
        self.selected = home
            .projects()
            .iter()
            .map(|project| (project.id, self.select(home, project)))
            .collect();
    }

    fn select(&self, home: &Snapshot, project: &Project) -> Selected {
        match tracker::of(project) {
            Tracker::Markdown => Selected::Markdown,
            Tracker::Configured(tracked) => {
                match (self.connect)(&self.data, home, tracked) {
                    Ok(connection) => {
                        Selected::Configured(Box::new(Configured {
                            name: tracked.name.clone(),
                            backends: tracked.backends.clone(),
                            canvases: connection.canvases,
                            milestones: connection.milestones,
                            connector: connection.connector,
                        }))
                    }
                    Err(error) => Selected::Unbuilt(format!(
                        "the tracker of {}: {error}",
                        tracked.name
                    )),
                }
            }
        }
    }

    fn selected(&self, project: ProjectId) -> Result<&Selected, String> {
        self.selected
            .get(&project)
            .ok_or_else(|| format!("no project {project} in the home"))
    }

    pub async fn look(
        &self,
        home: &Snapshot,
        key: &IssueKey,
    ) -> Result<IssueReading, String> {
        match self.selected(key.project)? {
            Selected::Markdown => Ok(home.reading(key)),
            Selected::Configured(configured) => {
                configured.look(&self.data, home, key, false).await
            }
            Selected::Unbuilt(reason) => Err(reason.clone()),
        }
    }

    pub async fn read(
        &self,
        home: &Snapshot,
        key: &IssueKey,
    ) -> Result<IssueReading, String> {
        match self.selected(key.project)? {
            Selected::Markdown => Ok(home.reading(key)),
            Selected::Configured(configured) => {
                configured.look(&self.data, home, key, true).await
            }
            Selected::Unbuilt(reason) => Err(reason.clone()),
        }
    }

    pub async fn listing(
        &self,
        home: &Snapshot,
        project: ProjectId,
        offline: bool,
    ) -> Result<IssueListing, String> {
        match self.selected(project)? {
            Selected::Markdown => Ok(home.listed(project)),
            Selected::Configured(configured) => {
                configured.listing(&self.data, home, project, offline).await
            }
            Selected::Unbuilt(reason) => Err(reason.clone()),
        }
    }

    pub async fn refresh(
        &self,
        home: &Snapshot,
        project: ProjectId,
    ) -> Result<Result<(), ReadFailure>, String> {
        let listing = self.listing(home, project, false).await?;
        Ok(listing.status.failure.map_or(Ok(()), Err))
    }

    pub async fn write(
        &self,
        home: &ReadHome,
        root: &Path,
        change: &Change,
    ) -> Result<Written, String> {
        match self.selected(change.observation.project())? {
            Selected::Markdown => {
                let file = home.encode(change)?;
                let path = root.join(file.path());
                std::fs::create_dir_all(root.join(file.folder()))
                    .and_then(|()| std::fs::write(&path, &file.text))
                    .map_err(|err| format!("{}: {err}", path.display()))?;
                Ok(Written {
                    file: Some(file.path()),
                    id: change.observation.id().clone(),
                })
            }
            Selected::Configured(configured) => configured
                .write(&self.data, &home.snapshot, change)
                .await
                .map(|id| Written { file: None, id }),
            Selected::Unbuilt(reason) => Err(reason.clone()),
        }
    }

    pub fn touches_issue(
        &self,
        home: &ReadHome,
        change: &Change,
    ) -> Result<Vec<String>, String> {
        match self.selected(change.observation.project())? {
            Selected::Markdown => Ok(Vec::from([home.encode(change)?.path()])),
            Selected::Configured(_) => Ok(Vec::new()),
            Selected::Unbuilt(reason) => Err(reason.clone()),
        }
    }

    pub fn register(
        &self,
        project: ProjectId,
        registry: &mut Registry,
    ) -> Result<Result<(), ReadFailure>, String> {
        match self.selected(project)? {
            Selected::Markdown => Ok(Ok(())),
            Selected::Configured(configured) => {
                Ok(configured.register(registry))
            }
            Selected::Unbuilt(reason) => Err(reason.clone()),
        }
    }

    fn store(
        &self,
        project: ProjectId,
    ) -> Result<&dyn CanvasStore, StoreError> {
        match self.selected(project).map_err(unavailable)? {
            Selected::Markdown => Ok(&*self.markdown),
            Selected::Configured(configured) => Ok(&*configured.canvases),
            Selected::Unbuilt(reason) => Err(unavailable(reason.as_str())),
        }
    }

    fn store_mut(
        &mut self,
        project: ProjectId,
    ) -> Result<&mut dyn CanvasStore, StoreError> {
        match self.selected.get_mut(&project) {
            Some(Selected::Markdown) => Ok(&mut *self.markdown),
            Some(Selected::Configured(configured)) => {
                Ok(&mut *configured.canvases)
            }
            Some(Selected::Unbuilt(reason)) => {
                Err(unavailable(reason.as_str()))
            }
            None => {
                Err(unavailable(format!("no project {project} in the home")))
            }
        }
    }

    fn markdown(&self, project: ProjectId) -> bool {
        matches!(self.selected.get(&project), Some(Selected::Markdown))
    }
}

impl Configured {
    fn register(&self, registry: &mut Registry) -> Result<(), ReadFailure> {
        if registry
            .preflight(&self.backends, Capability::ReadIssues)
            .is_ok()
        {
            return Ok(());
        }
        let reader = self.connector.connect()?;
        registry
            .register_tracker(reader.registration, reader.tracker)
            .map_err(ReadFailure::Refused)
    }

    async fn write(
        &self,
        data: &Path,
        home: &Snapshot,
        change: &Change,
    ) -> Result<IssueId, String> {
        let mut registry = Registry::default();
        self.register(&mut registry)
            .map_err(|failure| failure.to_string())?;
        let operations =
            Operations::home(data).map_err(|error| error.to_string())?;
        let project = registry.project(&self.backends);
        let fresh = operations.handle().map_err(|error| error.to_string())?;
        let id = if change.created {
            project.open_issue(&operations, fresh, change).await
        } else {
            logged(&project, &operations, change).await?;
            edited(&project, &operations, fresh, change).await
        }
        .map_err(|error| error.to_string())?;
        let issue = Lookup {
            project: change.observation.project(),
            id: id.clone(),
        };
        noted(&project, &operations, &issue, &change.mutations)
            .await
            .map_err(|error| error.to_string())?;
        let followed = project
            .follow_milestones(&operations, followers(home, change, &id)?)
            .await;
        let cache = IssueCache::new(data, home.flow()?);
        project
            .issue(&cache, issue, ReadMode::Refresh)
            .await
            .map_err(|error| error.to_string())?;
        followed.map_err(|error| error.to_string())?;
        Ok(id)
    }

    fn mode(&self, registry: &mut Registry, fresh: bool) -> ReadMode {
        if fresh {
            self.register(registry)
                .map_or_else(ReadMode::Failed, |()| ReadMode::Refresh)
        } else {
            ReadMode::Cached
        }
    }

    async fn look(
        &self,
        data: &Path,
        home: &Snapshot,
        key: &IssueKey,
        fresh: bool,
    ) -> Result<IssueReading, String> {
        let mut registry = Registry::default();
        let mode = self.mode(&mut registry, fresh);
        let cache = IssueCache::new(data, home.flow()?);
        let lookup = Lookup {
            project: key.project,
            id: key.id.clone(),
        };
        let refreshing = matches!(mode, ReadMode::Refresh);
        let mut reading = registry
            .project(&self.backends)
            .issue(&cache, lookup, mode)
            .await
            .map_err(|error| error.to_string())?;
        let present = reading.record.as_ref().is_some_and(|record| {
            !matches!(record.state, IssueState::Deleted(_))
        });
        if refreshing && present && reading.status.failure.is_none() {
            reading.status.failure =
                self.canvases.refresh_issue(key).await.err();
        }
        Ok(reading)
    }

    async fn listing(
        &self,
        data: &Path,
        home: &Snapshot,
        project: ProjectId,
        offline: bool,
    ) -> Result<IssueListing, String> {
        let mut registry = Registry::default();
        let mode = self.mode(&mut registry, !offline);
        let refreshing = matches!(mode, ReadMode::Refresh);
        let cache = IssueCache::new(data, home.flow()?);
        let listing = registry
            .project(&self.backends)
            .issues(&cache, project, mode)
            .await
            .map_err(|error| error.to_string())?;
        Ok(self.refreshed(listing, refreshing).await)
    }

    async fn refreshed(
        &self,
        mut listing: IssueListing,
        refreshing: bool,
    ) -> IssueListing {
        if refreshing && listing.status.failure.is_none() {
            listing.status.failure =
                self.canvases.refresh(&listing).await.err();
        }
        listing
    }
}

fn followers(
    home: &Snapshot,
    change: &Change,
    opened: &IssueId,
) -> Result<Vec<(Lookup, Option<String>)>, String> {
    let after = home.with(change.observation.clone());
    let planned = change.observation.id();
    Ok(
        membership::followers(home.flow()?, &after.graph().issues, change)
            .into_iter()
            .map(|follower| {
                let id = if follower.issue.id == *planned {
                    opened
                } else {
                    &follower.issue.id
                };
                (
                    Lookup {
                        project: follower.issue.project,
                        id: id.clone(),
                    },
                    follower.title.map(String::from),
                )
            })
            .collect(),
    )
}

async fn noted(
    project: &crate::Project<'_>,
    operations: &Operations,
    issue: &Lookup,
    mutations: &[Mutation],
) -> Result<(), crate::WriteError> {
    let entries = mutations.iter().filter_map(|mutation| match mutation {
        Mutation::Note(entry) => Some(entry),
        _ => None,
    });
    for entry in entries {
        project
            .append_note(operations, operations.handle()?, issue.clone(), entry)
            .await?;
    }
    Ok(())
}

async fn logged(
    project: &crate::Project<'_>,
    operations: &Operations,
    change: &Change,
) -> Result<(), String> {
    let issue = Lookup {
        project: change.observation.project(),
        id: change.observation.id().clone(),
    };
    let fresh = operations.handle().map_err(|error| error.to_string())?;
    project
        .log_unlogged_move(operations, fresh, issue)
        .await
        .map(drop)
        .map_err(|error| error.to_string())
}

async fn edited(
    project: &crate::Project<'_>,
    operations: &Operations,
    handle: Handle,
    change: &Change,
) -> Result<IssueId, crate::WriteError> {
    let seen = change.observation.revision.clone().ok_or_else(|| {
        crate::WriteError::Unsupported(String::from(
            "the issue was read without a revision to compare",
        ))
    })?;
    let issue = Lookup {
        project: change.observation.project(),
        id: change.observation.id().clone(),
    };
    project
        .edit_issue(
            operations,
            handle,
            IssueEdit {
                issue: issue.clone(),
                seen,
                mutations: change.mutations.clone(),
            },
        )
        .await?;
    Ok(issue.id)
}

impl Trackers {
    fn milestone_store(
        &self,
        project: ProjectId,
    ) -> Result<&(dyn MilestoneStore + Send + Sync), String> {
        match self.selected(project)? {
            Selected::Markdown => Ok(self.markdown.as_ref()),
            Selected::Configured(configured) => {
                Ok(configured.milestones.as_ref())
            }
            Selected::Unbuilt(reason) => Err(reason.clone()),
        }
    }

    pub async fn latest_milestones(&self, project: ProjectId) -> Latest {
        let selection = match self.selected.get(&project) {
            Some(Selected::Configured(configured)) => {
                configured.backends.tracker.as_ref()
            }
            _ => None,
        };
        let cache = MilestoneCache::new(&self.data, project, selection);
        match self.milestones(project).await {
            Ok(records) => Latest {
                failure: cache.and_then(|kept| kept.keep(&records)).err(),
                records,
            },
            Err(failure) => Latest {
                records: cache.and_then(|kept| kept.load()).unwrap_or_default(),
                failure: Some(failure),
            },
        }
    }

    fn milestone_store_mut(
        &mut self,
        project: ProjectId,
    ) -> Result<&mut (dyn MilestoneStore + Send + Sync), String> {
        match self
            .selected
            .get_mut(&project)
            .ok_or_else(|| format!("no project {project} in the home"))?
        {
            Selected::Markdown => Ok(self.markdown.as_mut()),
            Selected::Configured(configured) => {
                Ok(configured.milestones.as_mut())
            }
            Selected::Unbuilt(reason) => Err(reason.clone()),
        }
    }

    pub async fn milestones(
        &self,
        project: ProjectId,
    ) -> Result<Vec<Record>, String> {
        self.milestone_store(project)?
            .milestones(project)
            .await
            .map_err(|error| error.to_string())
    }

    pub async fn open_milestone(
        &mut self,
        project: ProjectId,
        milestone: &Milestone,
    ) -> Result<Record, String> {
        self.milestone_store_mut(project)?
            .open(project, milestone)
            .await
            .map_err(|error| error.to_string())
    }

    pub async fn save_milestone(
        &mut self,
        project: ProjectId,
        record: &Record,
    ) -> Result<Wrote, String> {
        self.milestone_store_mut(project)?
            .save(project, record)
            .await
            .map_err(|error| error.to_string())
    }

    #[must_use]
    pub fn touches_milestone(
        &self,
        project: ProjectId,
        key: &str,
    ) -> Vec<String> {
        self.milestone_store(project).map_or_else(
            |_| Vec::new(),
            |store| store.touches_milestone(project, key),
        )
    }
}

fn unavailable(reason: impl Into<String>) -> StoreError {
    StoreError::Unavailable {
        reason: reason.into(),
    }
}

impl Trackers {
    pub fn canvases(&self) -> Result<Canvases, StoreError> {
        let mut held = self.markdown.all()?;
        held.canvases.retain(|key| self.markdown(key.project));
        let mut unavailable = Vec::new();
        for read in self.selected.values().filter_map(Selected::held) {
            match read {
                Ok(kept) => {
                    held.canvases.extend(kept.canvases);
                    held.strays.extend(kept.strays);
                }
                Err(reason) => unavailable.push(reason),
            }
        }
        held.canvases.sort();
        Ok(Canvases { held, unavailable })
    }
}

impl CanvasStore for Trackers {
    fn all(&self) -> Result<Held<CanvasKey>, StoreError> {
        self.canvases().map(|canvases| canvases.held)
    }

    fn list(
        &self,
        project: &ProjectId,
        issue: &IssueId,
    ) -> Result<Held<Result<CanvasEntry, Broken>>, StoreError> {
        self.store(*project)?.list(project, issue)
    }

    fn get(&self, key: &CanvasKey) -> Result<Option<CanvasFile>, StoreError> {
        self.store(key.project)?.get(key)
    }

    fn put<'a>(
        &'a mut self,
        key: &'a CanvasKey,
        file: &'a CanvasFile,
    ) -> Putting<'a> {
        match self.store_mut(key.project) {
            Ok(store) => store.put(key, file),
            Err(refused) => Box::pin(async move { Err(refused) }),
        }
    }

    fn touches(&self, key: &CanvasKey) -> Vec<String> {
        if self.markdown(key.project) {
            self.markdown.touches(key)
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests;
