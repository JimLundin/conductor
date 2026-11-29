use alloc::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Record, State, named};
use crate::flow::check::Finding;
use crate::flow::command::{self, Change, Mutation, subject};
use crate::flow::snapshot::Snapshot;
use crate::flow::{Flow, Role, Severity, Shape};
use crate::issue::Issue;
use crate::prelude::*;
use crate::{IssueKey, ProjectId};

pub const FIELD: &str = "milestone";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub project: ProjectId,
    pub milestones: Result<Vec<Record>, String>,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[schemars(rename = "MilestoneTally")]
pub struct Tally {
    pub open: usize,
    pub closed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Membership<'a> {
    pub project: ProjectId,
    pub title: &'a str,
}

#[must_use]
pub fn own(issue: &Issue) -> Option<&str> {
    issue
        .text(FIELD)
        .map(str::trim)
        .filter(|title| !title.is_empty())
}

#[must_use]
pub fn followed<'a>(flow: &Flow, issue: &'a Issue) -> Option<&'a IssueKey> {
    flow.relations
        .iter()
        .filter(|relation| {
            relation.shape == Shape::Hierarchy
                && relation.starts_from(&issue.kind)
        })
        .find_map(|relation| issue.links.get(&relation.name)?.first())
}

#[must_use]
pub fn of<'a>(
    flow: &Flow,
    issues: &'a [Issue],
    issue: &'a Issue,
) -> Option<Membership<'a>> {
    let holder = match followed(flow, issue) {
        Some(key) => issues
            .iter()
            .find(|held| held.project == key.project && held.id == key.id)?,
        None => issue,
    };
    own(holder).map(|title| Membership {
        project: holder.project,
        title,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Follower<'a> {
    pub issue: &'a Issue,
    pub title: Option<&'a str>,
}

#[must_use]
pub fn followers<'a>(
    flow: &Flow,
    issues: &'a [Issue],
    change: &Change,
) -> Vec<Follower<'a>> {
    let project = change.observation.project();
    let id = change.observation.id();
    let Some(changed) = issues
        .iter()
        .find(|held| held.project == project && held.id == *id)
    else {
        return Vec::new();
    };
    let reparented = change.mutations.iter().any(|mutation| match mutation {
        Mutation::Relate { relation, .. } => hierarchy(flow, changed, relation),
        Mutation::Set { field, .. } => hierarchy(flow, changed, field),
        _ => false,
    });
    let milestoned = change.mutations.iter().any(
        |mutation| matches!(mutation, Mutation::Set { field, .. } if field == FIELD),
    );
    let children = issues.iter().filter(|held| {
        milestoned
            && followed(flow, held)
                .is_some_and(|key| key.project == project && key.id == *id)
    });
    reparented
        .then_some(changed)
        .into_iter()
        .chain(children)
        .filter(|issue| {
            followed(flow, issue).is_none_or(|key| key.project == issue.project)
        })
        .map(|issue| Follower {
            issue,
            title: of(flow, issues, issue).map(|membership| membership.title),
        })
        .collect()
}

fn hierarchy(flow: &Flow, issue: &Issue, name: &str) -> bool {
    flow.relations.iter().any(|relation| {
        relation.shape == Shape::Hierarchy
            && relation.name == name
            && relation.starts_from(&issue.kind)
    })
}

pub fn members<'a>(
    flow: &'a Flow,
    issues: &'a [Issue],
    project: ProjectId,
    title: &'a str,
) -> impl Iterator<Item = &'a Issue> {
    issues.iter().filter(move |issue| {
        of(flow, issues, issue) == Some(Membership { project, title })
    })
}

#[must_use]
pub fn closes(flow: &Flow, issue: &Issue) -> bool {
    matches!(flow.role(issue), Some(Role::Terminal | Role::Dropped))
}

#[must_use]
pub fn tallied(
    flow: &Flow,
    issues: &[Issue],
    project: ProjectId,
) -> BTreeMap<String, Tally> {
    let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
    for issue in issues {
        if let Some(membership) = of(flow, issues, issue)
            .filter(|membership| membership.project == project)
        {
            let tally =
                tallies.entry(String::from(membership.title)).or_default();
            if closes(flow, issue) {
                tally.closed += 1;
            } else {
                tally.open += 1;
            }
        }
    }
    tallies
}

#[must_use]
pub fn refusal(
    home: &Snapshot,
    issue: &Issue,
    held: Option<&Result<Vec<Record>, String>>,
) -> Option<String> {
    let title = own(issue)?;
    let issues = &home.graph().issues;
    if let Some(problem) = home
        .flow()
        .ok()
        .and_then(|flow| own_of_child(home, flow, issues, issue))
    {
        return Some(format!(
            "{} {problem}",
            subject(home, issue.project, &issue.id)
        ));
    }
    match held? {
        Ok(records) => {
            named(&command::named(home, issue.project), records, title).err()
        }
        Err(reason) => Some(unreadable(reason)),
    }
}

fn own_of_child(
    home: &Snapshot,
    flow: &Flow,
    issues: &[Issue],
    issue: &Issue,
) -> Option<String> {
    own(issue)?;
    let parent = followed(flow, issue)?;
    let kind = issues
        .iter()
        .find(|held| held.project == parent.project && held.id == parent.id)
        .map_or("parent", |held| held.kind.as_str());
    Some(format!(
        "follows the milestone of its {kind} {} and takes none of its own",
        subject(home, parent.project, &parent.id)
    ))
}

fn unreadable(reason: &str) -> String {
    format!("its milestones can't be read: {reason}")
}

#[must_use]
pub fn findings(home: &Snapshot, kept: &[Kept]) -> Vec<Finding> {
    let Ok(flow) = home.flow() else {
        return Vec::new();
    };
    let issues = &home.graph().issues;
    let finding = |severity, subject: String, message| Finding {
        severity,
        subject: Some(subject),
        message,
    };
    let mut found = Vec::new();
    for issue in issues {
        let Some(title) = own(issue) else {
            continue;
        };
        let at = subject(home, issue.project, &issue.id);
        if let Some(problem) = own_of_child(home, flow, issues, issue) {
            found.push(finding(Severity::Error, at, problem));
            continue;
        }
        let project = command::named(home, issue.project);
        match kept.iter().find(|held| held.project == issue.project) {
            Some(Kept {
                milestones: Ok(records),
                ..
            }) => {
                if let Err(problem) = named(&project, records, title) {
                    found.push(finding(Severity::Error, at, problem));
                }
            }
            Some(Kept {
                milestones: Err(reason),
                ..
            }) => {
                found.push(finding(
                    Severity::Error,
                    project,
                    unreadable(reason),
                ));
            }
            None => {}
        }
    }
    for held in kept {
        let Ok(records) = &held.milestones else {
            continue;
        };
        for record in records
            .iter()
            .filter(|record| record.milestone.state == State::Closed)
        {
            let title = &record.milestone.title;
            let at = format!(
                "{} milestone {title:?}",
                command::named(home, held.project)
            );
            found.extend(
                members(flow, issues, held.project, title)
                    .filter(|issue| !closes(flow, issue))
                    .map(|issue| {
                        finding(
                            Severity::Warn,
                            at.clone(),
                            format!(
                                "is closed but {} is still open",
                                subject(home, issue.project, &issue.id)
                            ),
                        )
                    }),
            );
        }
    }
    found
}
