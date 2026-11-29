use github::access::routes::Address;
use home::issue::{IssueWrite, Lookup, NativeIssue, ReadFailure, SendFailure};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::de::IgnoredAny;

use crate::client::unsent;
use crate::tracking::{Response, native};
use crate::{Tracker, read_failure};

#[derive(serde::Serialize)]
struct Labels<'a> {
    labels: [&'a str; 1],
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum Patch<'a> {
    Title {
        title: &'a str,
    },
    Body {
        body: &'a str,
    },
    State {
        state: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        state_reason: Option<&'a str>,
    },
    Type {
        #[serde(rename = "type")]
        issue_type: &'a str,
    },
}

impl Tracker {
    pub(crate) async fn native_issue(
        &self,
        issue: Lookup,
    ) -> Result<NativeIssue, ReadFailure> {
        let address = Address::of(&issue.id)?;
        match self.fetch(address).await? {
            Response::Redirect(_) => Err(ReadFailure::IdentityConflict),
            Response::Gone => Err(ReadFailure::Deleted),
            Response::Issue(returned) => {
                let client = &self.client;
                let found = returned.issue;
                address.returned(found.number, found.pull_request.is_some())?;
                client.repository.verify_record(
                    &client.endpoint,
                    found.repository_url.as_str(),
                    found.url.as_str(),
                    found.number,
                )?;
                let node = found.node_id.clone();
                let mut native =
                    native(found, returned.state_reason, returned.issue_type);
                self.boarded(Vec::from([(node.as_str(), &mut native)]))
                    .await?;
                Ok(native)
            }
        }
    }

    pub(crate) async fn apply(
        &self,
        issue: Lookup,
        write: IssueWrite,
    ) -> Result<(), SendFailure> {
        if let IssueWrite::Board { field, to, .. } = &write {
            return self.set_board_field(issue, field, to).await;
        }
        let route = Address::of(&issue.id)
            .map_err(SendFailure::Rejected)?
            .route(&self.client.repository);
        let reader = &self.client.reader;
        let sent: Result<IgnoredAny, octocrab::Error> = match &write {
            IssueWrite::AddLabel(name) => {
                reader
                    .post(
                        format!("{route}/labels"),
                        Some(&Labels { labels: [name] }),
                    )
                    .await
            }
            IssueWrite::RemoveLabel(name) => {
                let label = utf8_percent_encode(name, NON_ALPHANUMERIC);
                reader
                    .delete(format!("{route}/labels/{label}"), None::<&()>)
                    .await
            }
            IssueWrite::Title { to, .. } => {
                reader.patch(route, Some(&Patch::Title { title: to })).await
            }
            IssueWrite::Body { to, .. } => {
                reader.patch(route, Some(&Patch::Body { body: to })).await
            }
            IssueWrite::Close { reason, .. } => {
                let state = Patch::State {
                    state: "closed",
                    state_reason: Some(reason),
                };
                reader.patch(route, Some(&state)).await
            }
            IssueWrite::Reopen { .. } => {
                let state = Patch::State {
                    state: "open",
                    state_reason: None,
                };
                reader.patch(route, Some(&state)).await
            }
            IssueWrite::IssueType { to, .. } => {
                let issue_type = self.issue_type(to).await?;
                reader
                    .patch(
                        route,
                        Some(&Patch::Type {
                            issue_type: &issue_type,
                        }),
                    )
                    .await
            }
            IssueWrite::Board { .. } => return Err(SendFailure::Invalid),
        };
        sent.map(drop).map_err(unsent)
    }
}

impl Tracker {
    pub(crate) async fn issue_type(
        &self,
        kind: &str,
    ) -> Result<String, SendFailure> {
        let types = self
            .client
            .issue_types()
            .await
            .map_err(|error| SendFailure::Rejected(read_failure(error)))?;
        github::board::issue_type(kind, &types)
            .map(String::from)
            .ok_or(SendFailure::Invalid)
    }

    async fn set_board_field(
        &self,
        issue: Lookup,
        field: &str,
        to: &str,
    ) -> Result<(), SendFailure> {
        let board = self.board.as_ref().ok_or(SendFailure::Invalid)?;
        let address = Address::of(&issue.id).map_err(SendFailure::Rejected)?;
        let Response::Issue(returned) =
            self.fetch(address).await.map_err(SendFailure::Rejected)?
        else {
            return Err(SendFailure::Rejected(ReadFailure::IdentityConflict));
        };
        board
            .client
            .set_board_field(&board.id, &returned.issue.node_id, field, to)
            .await
            .map_err(github::board::board_write_failure)
    }
}
