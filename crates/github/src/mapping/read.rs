use alloc::{collections::BTreeMap, format, string::String};
use home::UnixMillis;
use home::flow::{Flow, Role, command::stamp};
use home::issue::{Datum, NativeIssue};

use super::Findings;
use crate::board;
use crate::configuration::{Configuration, FieldSource};

pub(super) fn kind(flow: &Flow, native: &NativeIssue) -> String {
    native
        .issue_type
        .as_deref()
        .and_then(|issue_type| board::kind_of(flow, issue_type))
        .unwrap_or(&flow.default_kind)
        .into()
}

pub(super) fn stage(native: &NativeIssue) -> Option<String> {
    native.board.get(board::STAGE).cloned()
}

pub(super) fn fields(
    native: &NativeIssue,
    flow: &Flow,
    kind: &str,
    config: &Configuration,
    created: UnixMillis,
    mut fields: BTreeMap<String, Datum>,
) -> BTreeMap<String, Datum> {
    for mapping in &config.fields {
        let Some(field) = flow.field(kind, &mapping.name) else {
            continue;
        };
        let mapped = match &mapping.source {
            FieldSource::CreationTime => {
                Some(Datum::Text(creation_time(created)))
            }
            FieldSource::OrdinaryLabels => {
                Some(Datum::Texts(native.labels.clone()))
            }
            FieldSource::Board => board::field_of(&field.name)
                .and_then(|name| native.board.get(name))
                .cloned()
                .map(Datum::Text)
                .or_else(|| field.default.clone()),
            FieldSource::Metadata | FieldSource::Milestone => None,
        };
        if let Some(value) = mapped {
            fields.insert(field.name.clone(), value);
        }
    }
    fields
}

pub(super) fn status(
    record: &NativeIssue,
    flow: &Flow,
    config: &Configuration,
    findings: &mut Findings,
) -> String {
    if let Some(status) = record.board.get(board::STATUS) {
        let Some(declared) = flow.status(config.project, status) else {
            findings.error(format!(
                "board Status {status:?} is not on the project's board"
            ));
            return status.clone();
        };
        if let Some(within) =
            closed_role(record).filter(|role| *role != declared.role)
            && let Some(first) = flow.holding(config.project, within)
        {
            return String::from(first);
        }
        let expected = match declared.role {
            Role::Terminal => Some("completed"),
            Role::Dropped => Some("not_planned"),
            _ => None,
        };
        if expected.is_none() != record.open {
            let state = if record.open { "open" } else { "closed" };
            findings.error(format!(
                "board Status {status:?} conflicts with native {state} state"
            ));
        } else if let Some(reason) = record.reason.as_deref()
            && reason != expected.unwrap_or("reopened")
        {
            findings.warn(format!(
                "native state reason {reason:?} differs from board Status {status:?}"
            ));
        }
        return status.clone();
    }
    let defaults = &config.defaults;
    match (record.open, record.reason.as_deref()) {
        (true, None | Some("reopened")) => defaults.open.clone(),
        (false, None) => defaults.closed.clone(),
        (false, Some("completed")) => defaults.completed.clone(),
        (false, Some("not_planned")) => defaults.not_planned.clone(),
        (_, Some(other)) => {
            findings.error(format!(
                "unsupported native state reason {other:?} without a board Status"
            ));
            String::new()
        }
    }
}

fn closed_role(record: &NativeIssue) -> Option<Role> {
    match (record.open, record.reason.as_deref()) {
        (false, Some("completed")) => Some(Role::Terminal),
        (false, Some("not_planned")) => Some(Role::Dropped),
        _ => None,
    }
}

fn creation_time(created: UnixMillis) -> String {
    let to_second = stamp(created.secs());
    let fraction = created.subsec_millis();
    if fraction == 0 {
        to_second
    } else {
        format!("{}.{fraction:03}Z", to_second.trim_end_matches('Z'))
    }
}
