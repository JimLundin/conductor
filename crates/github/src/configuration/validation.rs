use super::{Configuration, Defaults, FieldMapping, FieldSource, File};
use crate::board;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use home::ProjectId;
use home::flow::{FieldRole, FieldType, Flow, Role};
use home::milestone::membership;

pub(super) fn configuration(
    file: File,
    flow: &Flow,
    project: ProjectId,
) -> Result<Configuration, String> {
    let completed = status(flow, project, Role::Terminal)?;
    let defaults = file.defaults.unwrap_or(Defaults {
        open: status(flow, project, Role::Idle)?,
        completed: completed.clone(),
        not_planned: status(flow, project, Role::Dropped)?,
        closed: completed,
    });
    check_defaults(&defaults, flow, project)?;
    let fields = fields(flow);
    Ok(Configuration {
        project,
        defaults,
        fields,
    })
}

fn status(
    flow: &Flow,
    project: ProjectId,
    role: Role,
) -> Result<String, String> {
    flow.holding(project, role)
        .map(String::from)
        .ok_or_else(|| format!("the flow has no {} status", role.word()))
}

fn check_defaults(
    defaults: &Defaults,
    flow: &Flow,
    project: ProjectId,
) -> Result<(), String> {
    for (name, value) in [
        ("open", &defaults.open),
        ("completed", &defaults.completed),
        ("not_planned", &defaults.not_planned),
        ("closed", &defaults.closed),
    ] {
        let role = flow
            .status(project, value)
            .map(|status| status.role)
            .ok_or_else(|| {
                format!("default {name}: no status is called {value:?}")
            })?;
        let allowed = match name {
            "open" => !matches!(role, Role::Terminal | Role::Dropped),
            "completed" => role == Role::Terminal,
            "not_planned" => role == Role::Dropped,
            _ => matches!(role, Role::Terminal | Role::Dropped),
        };
        if !allowed {
            return Err(format!(
                "default {name}: status {value:?} has an incompatible role"
            ));
        }
    }
    Ok(())
}

fn fields(flow: &Flow) -> Vec<FieldMapping> {
    let mut fields = BTreeMap::new();
    for field in flow
        .fields
        .iter()
        .chain(flow.kinds.iter().flat_map(|kind| &kind.fields))
    {
        let source = match field.role {
            Some(FieldRole::Created) => FieldSource::CreationTime,
            Some(FieldRole::Labels) => FieldSource::OrdinaryLabels,
            _ if field.name == membership::FIELD => FieldSource::Milestone,
            _ if board::field_of(&field.name).is_some()
                && matches!(field.value, FieldType::Enum(_)) =>
            {
                FieldSource::Board
            }
            _ => FieldSource::Metadata,
        };
        fields.entry(field.name.clone()).or_insert(source);
    }
    fields
        .into_iter()
        .map(|(name, source)| FieldMapping { name, source })
        .collect()
}
