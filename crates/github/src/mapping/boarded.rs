use alloc::{collections::BTreeMap, string::String};
use home::flow::Flow;
use home::issue::{KIND, NativeIssue, STAGE};

use crate::board::{PRIORITY, STAGE as STAGE_FIELD, kind_of};

pub(super) fn overlay(
    flow: &Flow,
    native: &NativeIssue,
    managed: &mut BTreeMap<String, String>,
) {
    if let Some(kind) = native
        .issue_type
        .as_deref()
        .and_then(|issue_type| kind_of(flow, issue_type))
    {
        managed.insert(String::from(KIND), String::from(kind));
    }
    for (field, name) in [(STAGE, STAGE_FIELD), ("priority", PRIORITY)] {
        if let Some(value) = native.board.get(name) {
            managed.insert(String::from(field), value.clone());
        }
    }
}
