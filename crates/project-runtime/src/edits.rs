use home::flow::command::Mutation;
use home::issue::{Lookup, NativeIssue, SendFailure};
use home::operations::{Advance, Handle, Intent};

use crate::operations::{Attempt, Operations};
use crate::relations::relations;
use crate::{IssueTracker, Project, WriteError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueEdit {
    pub issue: Lookup,
    pub seen: String,
    pub mutations: Vec<Mutation>,
}

impl Project<'_> {
    pub async fn edit_issue(
        &self,
        operations: &Operations,
        handle: Handle,
        edit: IssueEdit,
    ) -> Result<NativeIssue, WriteError> {
        let tracker = self.writer()?;
        let observed = tracker
            .native(edit.issue.clone())
            .await
            .map_err(WriteError::Read)?;
        let intent = operations
            .status(handle)?
            .map(|record| record.intent)
            .map_or_else(|| planned(tracker, &observed, &edit), Ok)?;
        let edited = if intent.edits(&edit.issue, &edit.seen)?.is_empty() {
            observed
        } else {
            let attempt = operations.begin(handle, intent, true)?;
            deliver(tracker, attempt, edit.issue.clone(), observed).await?
        };
        let changes = relations(&edit.mutations);
        if changes.is_empty() {
            return Ok(edited);
        }
        self.related(operations, &edit.issue, edited.revision(), changes)
            .await
    }
}

impl Project<'_> {
    pub async fn follow_milestones(
        &self,
        operations: &Operations,
        followers: Vec<(Lookup, Option<String>)>,
    ) -> Result<(), WriteError> {
        let mut failed = None;
        for (issue, milestone) in followers {
            if let Err(error) =
                self.follow(operations, issue, milestone.as_deref()).await
            {
                failed.get_or_insert(error);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    async fn follow(
        &self,
        operations: &Operations,
        issue: Lookup,
        milestone: Option<&str>,
    ) -> Result<NativeIssue, WriteError> {
        let tracker = self.writer()?;
        let observed = tracker
            .native(issue.clone())
            .await
            .map_err(WriteError::Read)?;
        let Some(write) = tracker.following(&observed, milestone) else {
            return Ok(observed);
        };
        let intent =
            Intent::edit(&issue, observed.revision(), Vec::from([write]));
        let attempt = operations.begin(operations.handle()?, intent, true)?;
        deliver(tracker, attempt, issue, observed).await
    }
}

fn planned(
    tracker: &dyn IssueTracker,
    observed: &NativeIssue,
    edit: &IssueEdit,
) -> Result<Intent, WriteError> {
    Intent::unchanged(&edit.seen, observed)?;
    let writes = tracker
        .writes(&edit.issue, observed, &edit.mutations)
        .map_err(WriteError::Unsupported)?;
    Ok(Intent::edit(&edit.issue, edit.seen.clone(), writes))
}

pub async fn deliver(
    tracker: &dyn IssueTracker,
    mut attempt: Attempt,
    issue: Lookup,
    mut observed: NativeIssue,
) -> Result<NativeIssue, WriteError> {
    let handle = attempt.record().handle;
    let mut resuming = true;
    loop {
        let write = match attempt.advance(&observed, resuming)? {
            Advance::Done => return Ok(observed),
            Advance::Unknown => return Err(WriteError::Unsettled(handle)),
            Advance::Send(write) => write,
        };
        match tracker.write_issue(issue.clone(), write).await {
            Ok(()) => {}
            Err(SendFailure::Rejected(failure)) => {
                attempt.reject()?;
                return Err(WriteError::EditRejected {
                    handle,
                    applied: attempt.record().confirmed().len(),
                    failure,
                });
            }
            Err(SendFailure::Invalid) => {
                attempt.reject()?;
                return Err(WriteError::Invalid);
            }
            Err(SendFailure::Unknown) => {
                return Err(WriteError::Unsettled(handle));
            }
        }
        observed = tracker
            .native(issue.clone())
            .await
            .map_err(|_| WriteError::Unsettled(handle))?;
        resuming = false;
    }
}
