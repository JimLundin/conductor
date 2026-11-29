use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};
use core::fmt::Write as _;
use home::flow::Flow;
use home::issue::{KIND, STAGE, STATUS};

use crate::board::{self, StatusField, View};
use crate::configuration::{Configuration, FieldSource};

const PRIORITY: &str = "priority";

const ISSUE_TYPE: &str = "issue type";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub number: u64,
    pub labels: Vec<String>,
    pub issue_type: Option<String>,
    pub board: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Set {
    pub field: &'static str,
    pub field_id: String,
    pub option_id: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Left {
    NoIssueType {
        label: String,
        kind: String,
    },
    NoField {
        label: String,
        field: &'static str,
    },
    NoOption {
        label: String,
        field: &'static str,
        value: String,
    },
    Several {
        field: &'static str,
        labels: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub field: &'static str,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub number: u64,
    pub sets: Vec<Set>,
    pub issue_type: Option<String>,
    pub removed: Vec<String>,
    pub held: Vec<Held>,
    pub left: Vec<Left>,
}

impl Plan {
    #[must_use]
    pub const fn writes(&self) -> bool {
        !self.sets.is_empty()
            || self.issue_type.is_some()
            || !self.removed.is_empty()
    }

    const fn said(&self) -> bool {
        self.writes() || !self.left.is_empty()
    }
}

pub struct Context<'a> {
    pub flow: &'a Flow,
    pub config: &'a Configuration,
    pub view: &'a View,
    pub types: &'a [String],
}

impl Context<'_> {
    #[must_use]
    pub fn plan(&self, issue: &Found) -> Plan {
        let mut plan = Plan {
            number: issue.number,
            sets: Vec::new(),
            issue_type: None,
            removed: Vec::new(),
            held: Vec::new(),
            left: Vec::new(),
        };
        for name in [KIND, STATUS, STAGE, PRIORITY] {
            let labelled = self.labelled(name, &issue.labels);
            if labelled.is_empty() {
                continue;
            }
            if name == KIND {
                self.kind(issue, labelled, &mut plan);
            } else {
                self.field(name, issue, labelled, &mut plan);
            }
        }
        plan
    }

    fn labelled(&self, name: &str, labels: &[String]) -> Vec<(String, String)> {
        let Some(values) = managed(self.config, name) else {
            return Vec::new();
        };
        labels
            .iter()
            .filter_map(|label| {
                let lowercase = label.to_lowercase();
                values
                    .iter()
                    .find(|(_, mapped)| mapped.to_lowercase() == lowercase)
                    .map(|(value, _)| (label.clone(), value.clone()))
            })
            .collect()
    }

    fn kind(
        &self,
        issue: &Found,
        labelled: Vec<(String, String)>,
        plan: &mut Plan,
    ) {
        if let Some(held) = issue
            .issue_type
            .as_deref()
            .filter(|name| board::kind_of(self.flow, name).is_some())
        {
            plan.held.push(Held {
                field: ISSUE_TYPE,
                value: String::from(held),
            });
            plan.removed
                .extend(labelled.into_iter().map(|(label, _)| label));
            return;
        }
        if labelled.len() > 1 {
            plan.left.push(Left::Several {
                field: ISSUE_TYPE,
                labels: labelled.into_iter().map(|(label, _)| label).collect(),
            });
            return;
        }
        let Some((label, kind)) = labelled.into_iter().next() else {
            return;
        };
        match board::issue_type(&kind, self.types) {
            Some(name) => {
                plan.issue_type = Some(String::from(name));
                plan.removed.push(label);
            }
            None => plan.left.push(Left::NoIssueType { label, kind }),
        }
    }

    fn field(
        &self,
        name: &str,
        issue: &Found,
        labelled: Vec<(String, String)>,
        plan: &mut Plan,
    ) {
        let (field, held_by) = match name {
            STATUS => (board::STATUS, &self.view.status),
            STAGE => (board::STAGE, &self.view.stage),
            _ => (board::PRIORITY, &self.view.priority),
        };
        if let Some(value) = issue.board.get(field) {
            plan.held.push(Held {
                field,
                value: value.clone(),
            });
            plan.removed
                .extend(labelled.into_iter().map(|(label, _)| label));
            return;
        }
        if labelled.len() > 1 {
            plan.left.push(Left::Several {
                field,
                labels: labelled.into_iter().map(|(label, _)| label).collect(),
            });
            return;
        }
        let Some((label, value)) = labelled.into_iter().next() else {
            return;
        };
        let Some(StatusField { id, options }) = held_by else {
            plan.left.push(Left::NoField { label, field });
            return;
        };
        match board::option_for(options, &value).and_then(|o| o.id.clone()) {
            Some(option_id) => {
                plan.sets.push(Set {
                    field,
                    field_id: id.clone(),
                    option_id,
                    value,
                });
                plan.removed.push(label);
            }
            None => plan.left.push(Left::NoOption {
                label,
                field,
                value,
            }),
        }
    }

    #[must_use]
    pub fn unused(
        &self,
        defined: &[String],
        issues: &[Found],
        plans: &[Plan],
    ) -> Vec<String> {
        let recognised: BTreeSet<String> = [KIND, STATUS, STAGE, PRIORITY]
            .into_iter()
            .filter_map(|name| managed(self.config, name))
            .flat_map(|values| {
                values.values().map(|label| label.to_lowercase())
            })
            .collect();
        let carried: BTreeSet<String> = issues
            .iter()
            .zip(plans)
            .flat_map(|(issue, plan)| {
                issue
                    .labels
                    .iter()
                    .filter(|label| !plan.removed.contains(label))
                    .map(|label| label.to_lowercase())
            })
            .collect();
        defined
            .iter()
            .filter(|label| {
                let lowercase = label.to_lowercase();
                recognised.contains(&lowercase) && !carried.contains(&lowercase)
            })
            .cloned()
            .collect()
    }
}

fn managed<'a>(
    config: &'a Configuration,
    name: &str,
) -> Option<&'a BTreeMap<String, String>> {
    config
        .fields
        .iter()
        .find(|mapping| mapping.name == name)
        .and_then(|mapping| match &mapping.source {
            FieldSource::ManagedLabels { values } => Some(values),
            _ => None,
        })
}

#[must_use]
pub fn report(
    project: &str,
    plans: &[Plan],
    deleted: &[String],
    dry_run: bool,
) -> String {
    let mut said = String::new();
    if dry_run {
        let _said = writeln!(
            said,
            "dry run: nothing is written; `home project migrate-labels {project}` carries out this plan"
        );
    }
    for plan in plans.iter().filter(|plan| plan.said()) {
        let _said = writeln!(said, "#{}: {}", plan.number, line(plan));
    }
    if !deleted.is_empty() {
        let _said =
            writeln!(said, "delete label definitions: {}", deleted.join(", "));
    }
    let changed = plans.iter().filter(|plan| plan.writes()).count();
    let left = plans.iter().filter(|plan| !plan.left.is_empty()).count();
    let _said = writeln!(
        said,
        "issues read: {}; to change: {changed}; keeping a label: {left}",
        plans.len()
    );
    said
}

fn line(plan: &Plan) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut sets: Vec<String> = plan
        .sets
        .iter()
        .map(|set| format!("{} {}", set.field, set.value))
        .collect();
    if let Some(name) = &plan.issue_type {
        sets.push(format!("{ISSUE_TYPE} {name}"));
    }
    if !sets.is_empty() {
        parts.push(format!("set {}", sets.join(", ")));
    }
    for held in &plan.held {
        parts.push(format!("{} already {}", held.field, held.value));
    }
    if !plan.removed.is_empty() {
        parts.push(format!("remove {}", plan.removed.join(", ")));
    }
    for left in &plan.left {
        parts.push(match left {
            Left::NoIssueType { label, kind } => format!(
                "keep {label}: no issue type is named {kind}; add it in the account's settings under Issue types"
            ),
            Left::NoField { label, field } => format!(
                "keep {label}: the board has no {field} field; run `home project board` first"
            ),
            Left::NoOption {
                label,
                field,
                value,
            } => format!(
                "keep {label}: the board's {field} field has no option {value}; run `home project board` first"
            ),
            Left::Several { field, labels } => format!(
                "keep {}: several labels for the {field}; remove all but one",
                labels.join(", ")
            ),
        });
    }
    parts.join("; ")
}
