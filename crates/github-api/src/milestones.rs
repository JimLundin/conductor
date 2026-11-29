use std::sync::Arc;

use github::mapping::Native as At;
use github::milestone::{self, Assign, Native};
use home::ProjectId;
use home::issue::{ReadFailure, SendFailure};
use home::milestone::{Milestone, Record};
use home_store::{
    Keeping, MilestoneStore, Opening, Reading, StoreError, Wrote,
};
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::client::unsent;
use crate::tracking::request_error;
use crate::{Client, Github, Tracker, read_failure};

pub struct Milestones {
    pub(crate) project: ProjectId,
    pub(crate) github: Arc<Github>,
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
        self.assign(number, wanted).await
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
    fn client(&self) -> Result<Client, StoreError> {
        self.github
            .client()
            .map_err(|error| refused(read_failure(error)))
    }
}

fn refused(failure: impl std::fmt::Display) -> StoreError {
    StoreError::Unavailable {
        reason: format!("GitHub's milestones: {failure}"),
    }
}

fn writer(client: &Client) -> Result<&Client, StoreError> {
    client
        .writer()
        .map_err(|reason| StoreError::Unavailable { reason })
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
                .map(|native| milestone::record(native).map_err(refused))
                .collect()
        })
    }

    fn open<'a>(
        &'a mut self,
        _: ProjectId,
        opened: &'a Milestone,
    ) -> Opening<'a> {
        Box::pin(async move {
            let client = self.client()?;
            let writer = writer(&client)?;
            let native: Native = writer
                .reader
                .post(
                    milestone::route(&writer.repository),
                    Some(&milestone::write(opened)),
                )
                .await
                .map_err(|error| refused(request_error(error)))?;
            milestone::record(native).map_err(refused)
        })
    }

    fn save<'a>(&'a mut self, _: ProjectId, record: &'a Record) -> Keeping<'a> {
        Box::pin(async move {
            let client = self.client()?;
            let writer = writer(&client)?;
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
