use crate::issue::Issue;

use super::check::broken;
use super::eval::Move;
use crate::ProjectId;
use crate::flow::{Flow, Role};
use crate::prelude::*;

#[must_use]
pub fn opening(flow: &Flow, project: ProjectId) -> Option<&str> {
    flow.holding(project, Role::Idle)
}

#[must_use]
pub fn can_start(flow: &Flow, issues: &[&Issue], issue: &Issue) -> bool {
    let Some(active) = flow.holding(issue.project, Role::Active) else {
        return false;
    };
    if flow.role(issue) == Some(Role::Active) {
        return false;
    }
    let mut after = issue.clone();
    after.status = String::from(active);
    let moving = Move {
        from: Some(issue),
        to: Some(&after),
    };
    broken(flow, issues, &after, moving).next().is_none()
}

#[must_use]
pub fn started<'a>(
    flow: &'a Flow,
    issues: &[&Issue],
    issue: &Issue,
) -> Option<&'a str> {
    can_start(flow, issues, issue)
        .then(|| flow.holding(issue.project, Role::Active))
        .flatten()
}

#[must_use]
pub fn landed<'a>(flow: &'a Flow, issue: &Issue) -> Option<&'a str> {
    let role = flow.role(issue)?;
    matches!(role, Role::Idle | Role::Startable | Role::Active)
        .then(|| flow.holding(issue.project, Role::Review))
        .flatten()
}

#[cfg(test)]
mod tests;
