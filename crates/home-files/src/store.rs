use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use home::canvas::{
    Broken, CanvasEntry, CanvasFile, CanvasKey, CanvasName, Held, Stray,
    StrayReason,
};
use home::layout;
use home::milestone::{self, Milestone, Record};
use home::{IssueId, ProjectId, Slug, TrackerId as _};
use home_store::{
    CanvasStore, Keeping, MilestoneStore, Opening, Putting, Reading,
    StoreError, Wrote,
};

const SUFFIX: &str = ".json";

#[derive(Debug, Clone)]
pub struct FolderStore {
    root: PathBuf,
}

struct Found {
    name: String,
    folder: bool,
}

impl FolderStore {
    #[must_use]
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn issue(project: ProjectId, issue: &IssueId) -> String {
        format!("{}/{}", layout::issues(&project), segment(issue))
    }

    fn place(key: &CanvasKey) -> String {
        format!(
            "{}/{}{SUFFIX}",
            Self::issue(key.project, &key.issue),
            key.name
        )
    }

    fn path(&self, key: &CanvasKey) -> PathBuf {
        self.root.join(Self::place(key))
    }

    fn found(&self, folder: &str) -> Result<Vec<Found>, StoreError> {
        let path = self.root.join(folder);
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Vec::new());
            }
            Err(error) => return Err(unavailable(&path, &error)),
        };
        let mut found = entries
            .map(|read| {
                let entry = read.map_err(|error| unavailable(&path, &error))?;
                Ok(Found {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    folder: entry.path().is_dir(),
                })
            })
            .collect::<Result<Vec<Found>, StoreError>>()?;
        found.sort_by(|one, other| one.name.cmp(&other.name));
        Ok(found)
    }

    fn named(
        &self,
        project: ProjectId,
        issue: &IssueId,
    ) -> Result<Held<CanvasName>, StoreError> {
        let folder = Self::issue(project, issue);
        let mut held = Held::default();
        for found in self.found(&folder)? {
            let named = found
                .name
                .strip_suffix(SUFFIX)
                .and_then(|stem| CanvasName::parse(stem).ok());
            match (found.folder, named) {
                (false, Some(name)) => held.canvases.push(name),
                (true, _) => held.strays.push(Stray {
                    place: format!("{folder}/{}", found.name),
                    reason: StrayReason::Folder,
                }),
                (false, None) => held.strays.push(Stray {
                    place: format!("{folder}/{}", found.name),
                    reason: StrayReason::Unnamed,
                }),
            }
        }
        held.canvases.sort();
        Ok(held)
    }

    fn keys(&self, project: ProjectId) -> Result<Held<CanvasKey>, StoreError> {
        let folder = layout::issues(&project);
        let mut held = Held::default();
        for found in self
            .found(&folder)?
            .into_iter()
            .filter(|f| layout::issue_folder(&f.name, f.folder))
        {
            let Some(issue) =
                unsegment(&found.name).filter(|id| segment(id) == found.name)
            else {
                held.strays.push(Stray {
                    place: format!("{folder}/{}", found.name),
                    reason: StrayReason::NotAnIssue,
                });
                continue;
            };
            let named = self.named(project, &issue)?;
            held.canvases.extend(named.canvases.into_iter().map(|name| {
                CanvasKey {
                    project,
                    issue: issue.clone(),
                    name,
                }
            }));
            held.strays.extend(named.strays);
        }
        Ok(held)
    }
}

fn segment(issue: &IssueId) -> String {
    issue
        .to_string()
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') {
                char::from(byte).into()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn unsegment(text: &str) -> Option<IssueId> {
    let mut bytes = text.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        decoded.push(if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()?
        } else {
            byte
        });
    }
    home::tracker::Issuer::MARKDOWN.read(&String::from_utf8(decoded).ok()?)
}

impl CanvasStore for FolderStore {
    fn all(&self) -> Result<Held<CanvasKey>, StoreError> {
        let mut held = Held::default();
        for project in self
            .found(layout::ISSUES)?
            .iter()
            .filter(|found| found.folder)
            .filter_map(|found| ProjectId::parse(&found.name))
        {
            let kept = self.keys(project)?;
            held.canvases.extend(kept.canvases);
            held.strays.extend(kept.strays);
        }
        held.canvases.sort();
        Ok(held)
    }

    fn list(
        &self,
        project: &ProjectId,
        issue: &IssueId,
    ) -> Result<Held<Result<CanvasEntry, Broken>>, StoreError> {
        let named = self.named(*project, issue)?;
        let mut held = Held {
            canvases: Vec::new(),
            strays: named.strays,
        };
        for name in named.canvases {
            let key = CanvasKey {
                project: *project,
                issue: issue.clone(),
                name,
            };
            match self.get(&key) {
                Ok(Some(file)) => {
                    held.canvases.push(Ok(CanvasEntry::of(key.name, &file)));
                }
                Ok(None) => {
                    return Err(StoreError::Unavailable {
                        reason: format!(
                            "{}: gone while read",
                            self.path(&key).display()
                        ),
                    });
                }
                Err(StoreError::Invalid { error, .. }) => {
                    held.canvases.push(Err(Broken {
                        name: key.name,
                        error: *error,
                    }));
                }
                Err(error) => return Err(error),
            }
        }
        Ok(held)
    }

    fn get(&self, key: &CanvasKey) -> Result<Option<CanvasFile>, StoreError> {
        let path = self.path(key);
        match fs::read_to_string(&path) {
            Ok(text) => CanvasFile::parse(&text).map(Some).map_err(|error| {
                StoreError::Invalid {
                    key: key.clone(),
                    error: Box::new(error),
                }
            }),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(unavailable(&path, &error)),
        }
    }

    fn put<'a>(
        &'a mut self,
        key: &'a CanvasKey,
        file: &'a CanvasFile,
    ) -> Putting<'a> {
        Box::pin(async move {
            let path = self.path(key);
            fs::create_dir_all(
                self.root.join(Self::issue(key.project, &key.issue)),
            )
            .and_then(|()| fs::write(&path, file.encode()))
            .map(|()| Wrote {
                home_file: Some(Self::place(key)),
            })
            .map_err(|error| unavailable(&path, &error))
        })
    }

    fn touches(&self, key: &CanvasKey) -> Vec<String> {
        Vec::from([Self::place(key)])
    }
}

impl FolderStore {
    fn kept(&self, project: ProjectId) -> Result<Vec<Record>, StoreError> {
        let folder = layout::milestones(&project);
        let mut held = Vec::new();
        for found in self.found(&folder)? {
            let place = format!("{folder}/{}", found.name);
            let slug = found
                .name
                .strip_suffix(".md")
                .and_then(Slug::read)
                .filter(|_| !found.folder)
                .ok_or_else(|| {
                    failed(format!("{place}: isn't a milestone file"))
                })?;
            let text = fs::read_to_string(self.root.join(&place))
                .map_err(|error| failed(format!("{place}: {error}")))?;
            held.push(Record {
                key: slug.to_string(),
                milestone: milestone::decode(&text)
                    .map_err(|reason| failed(format!("{place}: {reason}")))?,
            });
        }
        Ok(held)
    }

    fn written(
        &self,
        project: ProjectId,
        slug: Slug,
        milestone: &Milestone,
    ) -> Result<Wrote, StoreError> {
        let place = layout::milestone_file(&project, &slug);
        let path = self.root.join(&place);
        fs::create_dir_all(self.root.join(layout::milestones(&project)))
            .and_then(|()| fs::write(&path, milestone::encode(milestone)))
            .map_err(|error| unavailable(&path, &error))?;
        Ok(Wrote {
            home_file: Some(place),
        })
    }

    fn minted(&self, project: ProjectId) -> Result<Slug, StoreError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let draws =
            core::array::from_fn(|_| getrandom::u64().unwrap_or_default());
        milestone::fresh(
            home::UnixSecs::since_epoch(now),
            &draws,
            &self.kept(project)?,
        )
        .ok_or_else(|| failed("no slug is free for the milestone"))
    }
}

impl MilestoneStore for FolderStore {
    fn milestones(&self, project: ProjectId) -> Reading<'_> {
        let held = self.kept(project);
        Box::pin(async move { held })
    }

    fn open<'a>(
        &'a mut self,
        project: ProjectId,
        milestone: &'a Milestone,
    ) -> Opening<'a> {
        Box::pin(async move {
            let slug = self.minted(project)?;
            self.written(project, slug, milestone)?;
            Ok(Record {
                key: slug.to_string(),
                milestone: milestone.clone(),
            })
        })
    }

    fn save<'a>(
        &'a mut self,
        project: ProjectId,
        record: &'a Record,
    ) -> Keeping<'a> {
        Box::pin(async move {
            let slug = Slug::read(&record.key).ok_or_else(|| {
                failed(format!("{:?} isn't a milestone slug", record.key))
            })?;
            self.written(project, slug, &record.milestone)
        })
    }

    fn touches_milestone(&self, project: ProjectId, key: &str) -> Vec<String> {
        Slug::read(key)
            .map(|slug| layout::milestone_file(&project, &slug))
            .into_iter()
            .collect()
    }
}

fn failed(reason: impl Into<String>) -> StoreError {
    StoreError::Unavailable {
        reason: reason.into(),
    }
}

fn unavailable(path: &Path, error: &io::Error) -> StoreError {
    StoreError::Unavailable {
        reason: format!("{}: {error}", path.display()),
    }
}

#[cfg(test)]
mod tests;
