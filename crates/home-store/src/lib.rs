mod contract;
mod memory;

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use home::canvas::{
    Broken, CanvasEntry, CanvasError, CanvasFile, CanvasKey, Held,
};
use home::milestone::{Milestone, Record};
use home::{IssueId, ProjectId};

pub use contract::{Plant, contract};
pub use memory::Memory;

pub type Kept = Box<dyn HomeStore + Send + Sync>;

pub trait HomeStore: CanvasStore + MilestoneStore {}

impl<T: CanvasStore + MilestoneStore> HomeStore for T {}

pub type Putting<'a> =
    Pin<Box<dyn Future<Output = Result<Wrote, StoreError>> + Send + 'a>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wrote {
    pub home_file: Option<String>,
}

pub trait CanvasStore {
    fn all(&self) -> Result<Held<CanvasKey>, StoreError>;

    fn list(
        &self,
        project: &ProjectId,
        issue: &IssueId,
    ) -> Result<Held<Result<CanvasEntry, Broken>>, StoreError>;

    fn get(&self, key: &CanvasKey) -> Result<Option<CanvasFile>, StoreError>;

    fn put<'a>(
        &'a mut self,
        key: &'a CanvasKey,
        file: &'a CanvasFile,
    ) -> Putting<'a>;

    fn touches(&self, _key: &CanvasKey) -> Vec<String> {
        Vec::new()
    }
}

pub type Reading<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<Record>, StoreError>> + Send + 'a>>;

pub type Opening<'a> =
    Pin<Box<dyn Future<Output = Result<Record, StoreError>> + Send + 'a>>;

pub type Keeping<'a> =
    Pin<Box<dyn Future<Output = Result<Wrote, StoreError>> + Send + 'a>>;

pub trait MilestoneStore {
    fn milestones(&self, project: ProjectId) -> Reading<'_>;

    fn open<'a>(
        &'a mut self,
        project: ProjectId,
        milestone: &'a Milestone,
    ) -> Opening<'a>;

    fn save<'a>(
        &'a mut self,
        project: ProjectId,
        record: &'a Record,
    ) -> Keeping<'a>;

    fn touches_milestone(
        &self,
        _project: ProjectId,
        _key: &str,
    ) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Unavailable {
        reason: String,
    },
    Refused {
        key: CanvasKey,
        reason: String,
    },
    Invalid {
        key: CanvasKey,
        error: Box<CanvasError>,
    },
}

impl fmt::Display for StoreError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable { reason } => out.write_str(reason),
            Self::Invalid { key, error } => write!(
                out,
                "canvas {} of {}/{}: {error}",
                key.name, key.project, key.issue
            ),
            Self::Refused { key, reason } => write!(
                out,
                "canvas {} of {}/{}: {reason}",
                key.name, key.project, key.issue
            ),
        }
    }
}

impl std::error::Error for StoreError {}
