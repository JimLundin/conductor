use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use home::UnixMillis;
use home::flow::{Flow, Role, command::stamp};
use home::issue::{self, Datum, NativeIssue};

use super::Findings;
use crate::configuration::{Configuration, FieldSource};

pub(super) struct Labels {
    pub managed: BTreeMap<String, String>,
    pub ordinary: Vec<String>,
}

impl Labels {
    pub fn read(
        config: &Configuration,
        names: &[String],
        findings: &mut Findings,
    ) -> Self {
        let mut managed = BTreeMap::new();
        let mut ordinary = Vec::new();
        let namespace = config.namespace.to_lowercase();
        for name in names {
            let lowercase = name.to_lowercase();
            if !lowercase.starts_with(&namespace) {
                ordinary.push(name.clone());
                continue;
            }
            let matched = config.fields.iter().find_map(|mapping| {
                let FieldSource::ManagedLabels { values } = &mapping.source
                else {
                    return None;
                };
                values
                    .iter()
                    .find(|(_, label)| label.to_lowercase() == lowercase)
                    .map(|(value, _)| (&mapping.name, value))
            });
            match matched {
                None => {
                    findings.error(format!("unknown managed label {name:?}"));
                }
                Some((field, value)) => {
                    if let Some(previous) =
                        managed.insert(field.clone(), value.clone())
                    {
                        findings.error(format!("multiple managed labels for {field:?}: {previous:?} and {value:?}"));
                    }
                }
            }
        }
        Self { managed, ordinary }
    }

    pub fn fields(
        self,
        flow: &Flow,
        kind: &str,
        config: &Configuration,
        created: UnixMillis,
        mut fields: BTreeMap<String, Datum>,
        findings: &mut Findings,
    ) -> BTreeMap<String, Datum> {
        for mapping in &config.fields {
            let Some(field) = flow.field(kind, &mapping.name) else {
                if self.managed.contains_key(&mapping.name)
                    && !matches!(
                        mapping.name.as_str(),
                        issue::KIND | issue::STAGE | issue::STATUS
                    )
                {
                    findings.error(format!(
                        "managed label for {:?} is not a field of {kind:?}",
                        mapping.name
                    ));
                }
                continue;
            };
            let mapped = match &mapping.source {
                FieldSource::CreationTime => {
                    Some(Datum::Text(creation_time(created)))
                }
                FieldSource::OrdinaryLabels => {
                    Some(Datum::Texts(self.ordinary.clone()))
                }
                FieldSource::ManagedLabels { .. } => self
                    .managed
                    .get(&field.name)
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

    pub fn status(
        &self,
        record: &NativeIssue,
        flow: &Flow,
        config: &Configuration,
        findings: &mut Findings,
    ) -> String {
        let label = self.managed.get(home::issue::STATUS);
        let held: Option<(&String, &str)> = if config.board {
            if let Some(left) = label {
                findings.warn(format!("status label {left:?} is left from before the board, whose Status field holds the status"));
            }
            record
                .board
                .get(crate::board::STATUS)
                .map(|status| (status, "board Status"))
        } else {
            label.map(|status| (status, "status label"))
        };
        if let Some((status, source)) = held {
            let Some(declared) = flow.status(config.project, status) else {
                findings.error(format!(
                    "{source} {status:?} is not on the project's board"
                ));
                return status.clone();
            };
            if config.board
                && let Some(within) =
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
                    "{source} {status:?} conflicts with native {state} state"
                ));
            } else if let Some(reason) = record.reason.as_deref()
                && reason != expected.unwrap_or("reopened")
            {
                findings.warn(format!(
                    "native state reason {reason:?} differs from {source} {status:?}"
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
                findings.error(format!("unsupported native state reason {other:?} without a status label"));
                String::new()
            }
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
