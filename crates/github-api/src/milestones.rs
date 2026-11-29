use std::sync::Arc;

use github::mapping::Native as At;
use github::milestone::{self, Assign, Native};
use home::ProjectId;
use home::Slug;
use home::issue::{ReadFailure, SendFailure};
use home::milestone::{Milestone, Record};
use home_store::{Keeping, MilestoneStore, Reading, Wrote};
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::client::unsent;
use crate::tracking::request_error;
use crate::{Client, Github, Tracker, read_failure};

pub struct Milestones {
    pub(crate) project: ProjectId,
    pub(crate) github: Arc<Github>,
}

#[derive(serde::Deserialize)]
struct Child {
    url: String,
}

impl Client {
    async fn pages<T: DeserializeOwned>(
        &self,
        route: &str,
        filter: &[(&str, &str)],
    ) -> Result<Vec<T>, ReadFailure> {
        let mut found = Vec::new();
        for page in 1_u32.. {
            let number = page.to_string();
            let mut query = Vec::from(filter);
            query.extend([("per_page", "100"), ("page", number.as_str())]);
            let read: octocrab::Page<T> = self
                .reader
                .get(route, Some(&query))
                .await
                .map_err(request_error)?;
            found.extend(read.items);
            if read.next.is_none() {
                break;
            }
        }
        Ok(found)
    }

    async fn native_milestones(&self) -> Result<Vec<Native>, ReadFailure> {
        self.pages(&milestone::route(&self.repository), &[("state", "all")])
            .await
    }

    fn writer(&self) -> Result<&Self, String> {
        if self.writes {
            Ok(self)
        } else {
            Err(format!(
                "the credential of {} doesn't write issues",
                self.repository
            ))
        }
    }
}

impl Tracker {
    pub(crate) async fn set_milestone(
        &self,
        number: u64,
        to: Option<&str>,
    ) -> Result<(), SendFailure> {
        let wanted = match to {
            None => None,
            Some(title) => Some(
                milestone::numbered(
                    &self
                        .client
                        .native_milestones()
                        .await
                        .map_err(SendFailure::Rejected)?,
                    title,
                )
                .ok_or(SendFailure::Invalid)?,
            ),
        };
        for child in self.children_here(number).await? {
            self.assign(child, wanted).await?;
        }
        self.assign(number, wanted).await
    }

    async fn children_here(
        &self,
        number: u64,
    ) -> Result<Vec<u64>, SendFailure> {
        let client = &self.client;
        let route = client.repository.sub_issues_route(&At::Here(number));
        let children: Vec<Child> = client
            .pages(&route, &[])
            .await
            .map_err(SendFailure::Rejected)?;
        let mut here = Vec::new();
        for child in children {
            if let At::Here(found) = client
                .repository
                .native(&client.endpoint, &child.url)
                .map_err(SendFailure::Rejected)?
            {
                here.push(found);
            }
        }
        Ok(here)
    }

    async fn assign(
        &self,
        number: u64,
        milestone: Option<u64>,
    ) -> Result<(), SendFailure> {
        let route = self.client.repository.issue(&At::Here(number));
        self.client
            .reader
            .patch::<IgnoredAny, _, _>(route, Some(&Assign { milestone }))
            .await
            .map(drop)
            .map_err(unsent)
    }
}

impl Milestones {
    fn client(&self) -> Result<Client, String> {
        self.github
            .client()
            .map_err(|error| refused(read_failure(error)))
    }
}

fn refused(failure: impl std::fmt::Display) -> String {
    format!("GitHub's milestones: {failure}")
}

impl MilestoneStore for Milestones {
    fn milestones(&self, project: ProjectId) -> Reading<'_> {
        Box::pin(async move {
            if project != self.project {
                return Ok(Vec::new());
            }
            self.client()?
                .native_milestones()
                .await
                .map_err(refused)?
                .into_iter()
                .map(milestone::record)
                .collect()
        })
    }

    fn open<'a>(
        &'a mut self,
        _: ProjectId,
        _: Slug,
        opened: &'a Milestone,
    ) -> Keeping<'a> {
        Box::pin(async move {
            let client = self.client()?;
            let writer = client.writer()?;
            writer
                .reader
                .post::<_, IgnoredAny>(
                    milestone::route(&writer.repository),
                    Some(&milestone::write(opened)),
                )
                .await
                .map_err(|error| refused(request_error(error)))?;
            Ok(Wrote::default())
        })
    }

    fn save<'a>(&'a mut self, _: ProjectId, record: &'a Record) -> Keeping<'a> {
        Box::pin(async move {
            let client = self.client()?;
            let writer = client.writer()?;
            writer
                .reader
                .patch::<IgnoredAny, _, _>(
                    format!(
                        "{}/{}",
                        milestone::route(&writer.repository),
                        record.key
                    ),
                    Some(&milestone::write(&record.milestone)),
                )
                .await
                .map_err(|error| refused(request_error(error)))?;
            Ok(Wrote::default())
        })
    }
}
