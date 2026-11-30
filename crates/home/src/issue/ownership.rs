use crate::IssueId;
use crate::prelude::*;
use serde::{Deserialize, Serialize};
use vcs::Repository;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub repository: Repository,
    pub issue: IssueId,
    pub branch: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reservation {
    Record(Owner),
    Existing(Owner),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conflict {
    OtherOwner(Owner),
    UnrecordedBranch,
    MultipleBranches,
}

pub fn reserve(
    repository: &Repository,
    issue: &IssueId,
    branch: &str,
    exists: bool,
    recorded: &[Owner],
) -> Result<Reservation, Conflict> {
    let owned: Vec<&Owner> = recorded
        .iter()
        .filter(|owner| {
            &owner.repository == repository && &owner.issue == issue
        })
        .collect();
    if owned.len() > 1 {
        return Err(Conflict::MultipleBranches);
    }
    let chosen = owned.first().map_or(branch, |owner| owner.branch.as_str());
    if let Some(other) = recorded.iter().find(|owner| {
        &owner.repository == repository
            && owner.branch == chosen
            && &owner.issue != issue
    }) {
        return Err(Conflict::OtherOwner(other.clone()));
    }
    if let Some(owner) = owned.first() {
        return Ok(Reservation::Existing((*owner).clone()));
    }
    if exists {
        return Err(Conflict::UnrecordedBranch);
    }
    Ok(Reservation::Record(Owner {
        repository: repository.clone(),
        issue: issue.clone(),
        branch: String::from(branch),
    }))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod scope_tests;

impl Reservation {
    #[must_use]
    pub const fn owner(&self) -> &Owner {
        match self {
            Self::Record(owner) | Self::Existing(owner) => owner,
        }
    }

    pub fn requested(&self, branch: &str) -> Result<(), String> {
        if self.owner().branch == branch {
            Ok(())
        } else {
            Err(format!(
                "this issue owns {}; its branch cannot be renamed by a refreshed issue",
                self.owner().branch
            ))
        }
    }
}
