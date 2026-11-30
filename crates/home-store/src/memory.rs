use std::collections::BTreeMap;

use home::canvas::{
    Broken, CanvasEntry, CanvasError, CanvasFile, CanvasKey, CanvasName, Held,
    Stray,
};
use home::milestone::{Milestone, Record};
use home::{IssueId, ProjectId, Slug};

use crate::{
    CanvasStore, Keeping, MilestoneStore, Opening, Putting, Reading,
    StoreError, Wrote,
};

#[derive(Debug, Default)]
pub struct Memory {
    issues: BTreeMap<(ProjectId, IssueId), Folder>,
    strays: Vec<Stray>,
    milestones: BTreeMap<(ProjectId, String), Milestone>,
}

#[derive(Debug, Default)]
struct Folder {
    canvases: BTreeMap<CanvasName, Result<CanvasFile, CanvasError>>,
    strays: Vec<Stray>,
}

impl Memory {
    pub fn keep(&mut self, key: &CanvasKey, file: &CanvasFile) {
        self.folder(key)
            .canvases
            .insert(key.name.clone(), Ok(file.clone()));
    }

    pub fn spoil(&mut self, key: CanvasKey, error: CanvasError) {
        self.folder(&key).canvases.insert(key.name, Err(error));
    }

    pub fn stray(
        &mut self,
        project: ProjectId,
        under: Option<IssueId>,
        stray: Stray,
    ) {
        match under {
            Some(issue) => self
                .issues
                .entry((project, issue))
                .or_default()
                .strays
                .push(stray),
            None => self.strays.push(stray),
        }
    }

    fn folder(&mut self, key: &CanvasKey) -> &mut Folder {
        self.issues
            .entry((key.project, key.issue.clone()))
            .or_default()
    }
}

impl Folder {
    fn listed(&self) -> Held<Result<CanvasEntry, Broken>> {
        Held {
            canvases: self
                .canvases
                .iter()
                .map(|(name, kept)| match kept {
                    Ok(file) => Ok(CanvasEntry::of(name.clone(), file)),
                    Err(error) => Err(Broken {
                        name: name.clone(),
                        error: error.clone(),
                    }),
                })
                .collect(),
            strays: self.strays.clone(),
        }
    }
}

impl CanvasStore for Memory {
    fn all(&self) -> Result<Held<CanvasKey>, StoreError> {
        Ok(Held {
            canvases: self
                .issues
                .iter()
                .flat_map(|((project, issue), folder)| {
                    folder.canvases.keys().map(move |name| CanvasKey {
                        project: *project,
                        issue: issue.clone(),
                        name: name.clone(),
                    })
                })
                .collect(),
            strays: self
                .issues
                .values()
                .flat_map(|folder| folder.strays.iter().cloned())
                .chain(self.strays.iter().cloned())
                .collect(),
        })
    }

    fn list(
        &self,
        project: &ProjectId,
        issue: &IssueId,
    ) -> Result<Held<Result<CanvasEntry, Broken>>, StoreError> {
        Ok(self
            .issues
            .get(&(*project, issue.clone()))
            .map_or_else(Held::default, Folder::listed))
    }

    fn get(&self, key: &CanvasKey) -> Result<Option<CanvasFile>, StoreError> {
        self.issues
            .get(&(key.project, key.issue.clone()))
            .and_then(|folder| folder.canvases.get(&key.name))
            .cloned()
            .transpose()
            .map_err(|error| StoreError::Invalid {
                key: key.clone(),
                error: Box::new(error),
            })
    }

    fn put<'a>(
        &'a mut self,
        key: &'a CanvasKey,
        file: &'a CanvasFile,
    ) -> Putting<'a> {
        Box::pin(async move {
            self.keep(key, file);
            Ok(Wrote::default())
        })
    }
}

impl MilestoneStore for Memory {
    fn milestones(&self, project: ProjectId) -> Reading<'_> {
        let held = self
            .milestones
            .range((project, String::new())..)
            .take_while(|((of, _), _)| *of == project)
            .map(|((_, key), milestone)| Record {
                key: key.clone(),
                milestone: milestone.clone(),
            })
            .collect();
        Box::pin(async move { Ok(held) })
    }

    fn open<'a>(
        &'a mut self,
        project: ProjectId,
        milestone: &'a Milestone,
    ) -> Opening<'a> {
        let held = self
            .milestones
            .range((project, String::new())..)
            .take_while(|((of, _), _)| *of == project)
            .count();
        let key = Slug::new(u64::try_from(held).map_or(u64::MAX, |n| n + 1))
            .to_string();
        self.milestones
            .insert((project, key.clone()), milestone.clone());
        let opened = Record {
            key,
            milestone: milestone.clone(),
        };
        Box::pin(async move { Ok(opened) })
    }

    fn save<'a>(
        &'a mut self,
        project: ProjectId,
        record: &'a Record,
    ) -> Keeping<'a> {
        let kept = self
            .milestones
            .get_mut(&(project, record.key.clone()))
            .map(|milestone| *milestone = record.milestone.clone());
        Box::pin(async move {
            kept.map(|()| Wrote::default()).ok_or_else(|| {
                StoreError::Unavailable {
                    reason: format!("no milestone {} to save", record.key),
                }
            })
        })
    }
}

#[cfg(test)]
mod tests;
