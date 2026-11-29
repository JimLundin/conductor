use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};
use home::flow::{Colour, FieldType, Flow, Status};
use serde::{Deserialize, Serialize};

use crate::access::{AccessError, Repository};

pub const STATUS: &str = "Status";

pub const ACTOR: &str = "github";

pub const AUTO_ADD: &str = "Auto-add to project";

pub const ITEM_REOPENED: &str = "Item reopened";

pub const STAGE: &str = "Stage";

pub const PRIORITY: &str = "Priority";

pub const PRIORITY_FIELD: &str = "priority";

#[must_use]
pub fn field_of(name: &str) -> Option<&'static str> {
    match name {
        home::issue::STAGE => Some(STAGE),
        PRIORITY_FIELD => Some(PRIORITY),
        _ => None,
    }
}

#[must_use]
pub fn values(flow: &Flow, field: &str) -> Vec<String> {
    match field {
        STAGE => flow.stages.iter().map(|stage| stage.name.clone()).collect(),
        PRIORITY => flow
            .fields
            .iter()
            .find(|declared| declared.name == PRIORITY_FIELD)
            .and_then(|declared| match &declared.value {
                FieldType::Enum(values) => Some(values.clone()),
                _ => None,
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[must_use]
pub fn issue_type<'a>(kind: &str, types: &'a [String]) -> Option<&'a str> {
    types
        .iter()
        .find(|name| name.eq_ignore_ascii_case(kind))
        .map(String::as_str)
}

#[must_use]
pub fn kind_of<'a>(flow: &'a Flow, issue_type: &str) -> Option<&'a str> {
    flow.kinds
        .iter()
        .find(|kind| kind.name.eq_ignore_ascii_case(issue_type))
        .map(|kind| kind.name.as_str())
}

#[must_use]
pub fn types_report(flow: &Flow, types: &[String]) -> String {
    let missing: Vec<&str> = flow
        .kinds
        .iter()
        .map(|kind| kind.name.as_str())
        .filter(|kind| issue_type(kind, types).is_none())
        .collect();
    if missing.is_empty() {
        String::from("issue types: one per kind\n")
    } else {
        format!(
            "issue types: no type is named after the kinds {}; add them in the account's settings under Issue types\n",
            missing.join(", ")
        )
    }
}

const TURNED_ON_IN_THE_UI: [&str; 2] = [AUTO_ADD, ITEM_REOPENED];

#[must_use]
pub fn credential(repository: &Repository) -> String {
    format!(
        "fleet/github-boards-{}",
        repository.owner().to_ascii_lowercase()
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusOption {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub color: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sync {
    pub options: Vec<StatusOption>,
    pub removed: Vec<String>,
}

impl Sync {
    #[must_use]
    pub fn changes(&self, existing: &[StatusOption]) -> bool {
        self.options != existing
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub name: String,
    pub colour: Option<&'static str>,
    pub description: Option<String>,
}

impl Wanted {
    #[must_use]
    pub fn statuses(statuses: &[Status]) -> Vec<Self> {
        statuses
            .iter()
            .map(|status| Self {
                name: status.name.clone(),
                colour: Some(colour(status.colour)),
                description: Some(status.role.word().to_string()),
            })
            .collect()
    }

    #[must_use]
    pub fn values(values: Vec<String>) -> Vec<Self> {
        values
            .into_iter()
            .map(|name| Self {
                name,
                colour: None,
                description: None,
            })
            .collect()
    }
}

#[must_use]
pub fn synced(wants: &[Wanted], existing: &[StatusOption]) -> Sync {
    let mut unclaimed: Vec<&StatusOption> = existing.iter().collect();
    let options = wants
        .iter()
        .map(|wanted| {
            let found = unclaimed
                .iter()
                .position(|option| same(&option.name, &wanted.name))
                .map(|at| unclaimed.remove(at));
            StatusOption {
                id: found.and_then(|option| option.id.clone()),
                name: wanted.name.clone(),
                color: wanted
                    .colour
                    .map(String::from)
                    .or_else(|| found.map(|option| option.color.clone()))
                    .unwrap_or_else(|| String::from(colour(None))),
                description: found
                    .map(|option| option.description.clone())
                    .or_else(|| wanted.description.clone())
                    .unwrap_or_default(),
            }
        })
        .collect();
    Sync {
        options,
        removed: unclaimed
            .into_iter()
            .map(|option| option.name.clone())
            .collect(),
    }
}

#[must_use]
pub fn add_request<'a>(
    board: &'a str,
    content: &'a [String],
) -> (String, BTreeMap<String, &'a str>) {
    use core::fmt::Write as _;
    let mut variables = BTreeMap::from([(String::from("board"), board)]);
    let mut declared = String::from("mutation($board: ID!");
    let mut added = String::new();
    for (at, id) in content.iter().enumerate() {
        let _declared = write!(declared, ", $c{at}: ID!");
        let _added = write!(
            added,
            " i{at}: addProjectV2ItemById(input: {{projectId: $board, contentId: $c{at}}}) {{ item {{ id }} }}"
        );
        variables.insert(format!("c{at}"), id.as_str());
    }
    (format!("{declared}) {{{added} }}"), variables)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Added {
    pub item: AddedItem,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AddedItem {
    pub id: String,
}

#[must_use]
pub fn added_items(
    mut reply: BTreeMap<String, Added>,
    count: usize,
) -> Option<Vec<String>> {
    (0..count)
        .map(|at| reply.remove(&format!("i{at}")).map(|added| added.item.id))
        .collect()
}

#[must_use]
pub fn status_named<'a>(
    statuses: &'a [Status],
    option: &str,
) -> Option<&'a Status> {
    statuses.iter().find(|status| same(option, &status.name))
}

#[must_use]
pub fn option_for<'a>(
    options: &'a [StatusOption],
    status: &str,
) -> Option<&'a StatusOption> {
    options.iter().find(|option| same(&option.name, status))
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FieldValue {
    pub name: Option<String>,
    #[serde(rename = "updatedAt")]
    pub updated: Option<String>,
    pub field: Option<FieldName>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FieldName {
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    pub values: BTreeMap<String, String>,
    pub status_set: Option<String>,
}

#[must_use]
pub fn held(statuses: &[Status], values: Vec<FieldValue>) -> Held {
    let mut held = Held::default();
    for value in values {
        let (Some(option), Some(field)) = (value.name, value.field) else {
            continue;
        };
        let read = if field.name == STATUS {
            held.status_set = value.updated;
            status_named(statuses, &option)
                .map_or(option, |status| status.name.clone())
        } else {
            option
        };
        held.values.insert(field.name, read);
    }
    held
}

fn same(option: &str, status: &str) -> bool {
    let words = |name: &str| {
        name.split([' ', '-', '_'])
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>()
    };
    words(option) == words(status)
}

#[must_use]
pub fn graphql_failure(kind: Option<&str>) -> AccessError {
    match kind {
        Some("FORBIDDEN" | "INSUFFICIENT_SCOPES") => {
            AccessError::PermissionDenied
        }
        Some("NOT_FOUND") => AccessError::RepositoryUnavailable,
        Some("RATE_LIMITED") => AccessError::RateLimited,
        _ => AccessError::RequestFailed,
    }
}

#[must_use]
pub const fn colour(colour: Option<Colour>) -> &'static str {
    match colour {
        None | Some(Colour::Gray) => "GRAY",
        Some(Colour::Blue) => "BLUE",
        Some(Colour::Green) => "GREEN",
        Some(Colour::Yellow) => "YELLOW",
        Some(Colour::Orange) => "ORANGE",
        Some(Colour::Red) => "RED",
        Some(Colour::Pink) => "PINK",
        Some(Colour::Purple) => "PURPLE",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StatusField {
    pub id: String,
    pub options: Vec<StatusOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub url: String,
    pub status: Option<StatusField>,
    pub stage: Option<StatusField>,
    pub priority: Option<StatusField>,
    pub workflows: Vec<Workflow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldWrite {
    Create,
    Update(String),
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPlan {
    pub name: &'static str,
    pub sync: Sync,
    pub write: FieldWrite,
}

#[must_use]
pub fn field_plans(flow: &Flow, view: &View) -> Vec<FieldPlan> {
    [(STAGE, &view.stage), (PRIORITY, &view.priority)]
        .into_iter()
        .filter_map(|(name, existing)| {
            let values = values(flow, name);
            if values.is_empty() {
                return None;
            }
            let held =
                existing.as_ref().map_or(&[][..], |field| &field.options);
            let sync = synced(&Wanted::values(values), held);
            let write = match existing {
                None => FieldWrite::Create,
                Some(field) if sync.changes(held) => {
                    FieldWrite::Update(field.id.clone())
                }
                Some(_) => FieldWrite::Keep,
            };
            Some(FieldPlan { name, sync, write })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetUp<'a> {
    pub created: Option<&'a str>,
    pub view: &'a View,
    pub sync: &'a Sync,
    pub fields: &'a [FieldPlan],
    pub added: usize,
}

#[must_use]
pub fn set_up_report(set_up: &SetUp<'_>) -> String {
    use core::fmt::Write as _;
    let mut said = String::new();
    if let Some(board) = set_up.created {
        let _said = writeln!(
            said,
            "created board {board} and wrote its id to {}",
            home::layout::HOME_FILE
        );
    }
    let names: Vec<&str> = set_up
        .sync
        .options
        .iter()
        .map(|option| option.name.as_str())
        .collect();
    let _said = writeln!(said, "board: {}", set_up.view.url);
    let _said = writeln!(said, "status options: {}", names.join(", "));
    if !set_up.sync.removed.is_empty() {
        let _said = writeln!(
            said,
            "removed status options: {}",
            set_up.sync.removed.join(", ")
        );
    }
    for FieldPlan {
        name: field, sync, ..
    } in set_up.fields
    {
        let names: Vec<&str> = sync
            .options
            .iter()
            .map(|option| option.name.as_str())
            .collect();
        let _said = writeln!(said, "{field} options: {}", names.join(", "));
        if !sync.removed.is_empty() {
            let _said = writeln!(
                said,
                "removed {field} options: {}",
                sync.removed.join(", ")
            );
        }
    }
    let _said = writeln!(said, "added {} open issues", set_up.added);
    said.push_str(&workflow_report(&set_up.view.url, &set_up.view.workflows));
    said
}

#[must_use]
pub fn access_report(
    project: &str,
    viewed: Result<Option<&View>, AccessError>,
) -> (String, bool) {
    match viewed {
        Ok(Some(view)) => (
            format!(
                "board: accessible at {}\n{}",
                view.url,
                workflow_report(&view.url, &view.workflows)
            ),
            false,
        ),
        Ok(None) => (
            format!(
                "board: none yet; `home project board {project}` creates it\n"
            ),
            false,
        ),
        Err(error) => (format!("board: {error}\n"), true),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Workflow {
    pub name: String,
    pub enabled: bool,
}

#[must_use]
pub fn workflows_off(workflows: &[Workflow]) -> Vec<&'static str> {
    TURNED_ON_IN_THE_UI
        .into_iter()
        .filter(|wanted| {
            !workflows
                .iter()
                .any(|workflow| workflow.name == *wanted && workflow.enabled)
        })
        .collect()
}

#[must_use]
pub fn workflow_report(url: &str, workflows: &[Workflow]) -> String {
    use core::fmt::Write as _;
    let mut report = String::new();
    for name in workflows_off(workflows) {
        let _written = writeln!(
            report,
            "board workflow {name} is off; turn it on at {url}/workflows"
        );
    }
    report
}

pub fn board_entry(board: &str) -> Result<String, String> {
    if board.is_empty()
        || !board.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
        })
    {
        return Err(format!("{board:?} is not a board id"));
    }
    Ok(format!("board = \"{board}\"\n"))
}

#[cfg(test)]
mod tests;
