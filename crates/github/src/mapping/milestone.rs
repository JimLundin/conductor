use alloc::string::String;
use home::flow::Flow;
use home::issue::{Datum, Issue, IssueWrite, NativeIssue};
use home::milestone::membership;

use crate::configuration::{Configuration, FieldSource};

pub(super) fn overlay(
    flow: &Flow,
    config: &Configuration,
    native: &NativeIssue,
    issue: &mut Issue,
) {
    let Some(title) = native.milestone.as_deref() else {
        return;
    };
    let field = config.fields.iter().find(|mapping| {
        mapping.source == FieldSource::Milestone
            && flow.field(&issue.kind, &mapping.name).is_some()
    });
    if let Some(mapping) = field
        && membership::followed(flow, issue).is_none()
    {
        issue
            .fields
            .insert(mapping.name.clone(), Datum::Text(String::from(title)));
    }
}

#[must_use]
pub fn following(
    config: &Configuration,
    observed: &NativeIssue,
    title: Option<&str>,
) -> Option<IssueWrite> {
    config
        .fields
        .iter()
        .any(|mapping| mapping.source == FieldSource::Milestone)
        .then(|| {
            title
                .map_or(Wanted::Cleared, |held| Wanted::Set(String::from(held)))
        })?
        .write(observed.milestone.as_deref())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wanted {
    Kept,
    Set(String),
    Cleared,
}

impl Wanted {
    pub(super) fn of(value: &Datum) -> Option<Self> {
        match value {
            Datum::Text(title) if title.trim().is_empty() => {
                Some(Self::Cleared)
            }
            Datum::Text(title) => Some(Self::Set(String::from(title.trim()))),
            _ => None,
        }
    }

    pub(super) fn write(&self, held: Option<&str>) -> Option<IssueWrite> {
        let to = match self {
            Self::Kept => return None,
            Self::Set(title) => Some(title.as_str()),
            Self::Cleared => None,
        };
        (to != held).then(|| IssueWrite::Milestone {
            from: held.map(String::from),
            to: to.map(String::from),
        })
    }
}

#[cfg(test)]
mod tests;
