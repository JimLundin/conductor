use crate::ProjectId;
use alloc::string::ToString;
use serde::Deserialize;
use toml::Value;

use crate::flow::Board;
use crate::layout::{Layout, PROJECT_FILE};
use crate::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub title: String,
    pub remote: Option<String>,
    pub root: String,
    pub profiles: Vec<String>,
    pub provides: Vec<String>,
    pub backends: crate::backend::Backends,
}

#[derive(Deserialize)]
struct File {
    name: String,
    title: String,
    remote: Option<String>,
    root: String,
    #[serde(default)]
    profiles: Vec<String>,
    #[serde(default)]
    provides: Vec<String>,
    #[serde(default)]
    backends: crate::backend::Backends,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub projects: Vec<Project>,
    pub problems: Vec<String>,
    pub boards: Vec<Board>,
}

#[must_use]
pub fn listed(folders: Vec<(String, Result<String, String>)>) -> Listing {
    let layout = Layout::Folders;
    unique(
        layout,
        folders
            .into_iter()
            .map(|(folder, text)| {
                text.and_then(|read| parse(&folder, &read))
                    .map_err(|problem| {
                        format!("{}: {problem}", layout.project(&folder))
                    })
            })
            .collect(),
    )
}

#[must_use]
pub fn tabled(tables: Vec<(String, Value)>) -> Listing {
    let layout = Layout::HomeFile;
    let mut boards = Vec::new();
    let mut listing = unique(
        layout,
        tables
            .into_iter()
            .map(|(key, value)| {
                table(&key, value)
                    .map(|(project, board)| {
                        boards.extend(board);
                        project
                    })
                    .map_err(|problem| {
                        format!("{}: {problem}", layout.project(&key))
                    })
            })
            .collect(),
    );
    boards.retain(|board: &Board| {
        listing
            .projects
            .iter()
            .any(|project| project.id == board.project)
    });
    listing.boards = boards;
    listing
}

fn unique(layout: Layout, read: Vec<Result<Project, String>>) -> Listing {
    let (mut projects, mut problems): (Vec<Project>, Vec<String>) =
        read.into_iter().fold(
            (Vec::new(), Vec::new()),
            |(mut projects, mut problems), read_project| {
                match read_project {
                    Ok(project) => projects.push(project),
                    Err(problem) => problems.push(problem),
                }
                (projects, problems)
            },
        );
    projects.sort_by_key(|project| project.id);
    let (unique, shared): (Vec<Project>, Vec<Project>) =
        projects.iter().cloned().partition(|project| {
            projects
                .iter()
                .filter(|other| other.name == project.name)
                .count()
                == 1
        });
    problems.extend(shared.iter().map(|project| {
        format!(
            "{}: another project is also called {:?}",
            layout.project(&project.id.to_string()),
            project.name
        )
    }));
    Listing {
        projects: unique,
        problems,
        boards: Vec::new(),
    }
}

pub fn parse(folder: &str, text: &str) -> Result<Project, String> {
    let id = ProjectId::parse(folder).ok_or_else(|| {
        String::from(
            "the folder's name is not a project id of 6 base 32 digits",
        )
    })?;
    let file = toml::from_str::<File>(text)
        .map_err(|err| format!("{PROJECT_FILE}: {err}"))?;
    file.backends
        .validate()
        .map_err(|problem| format!("{PROJECT_FILE}: {problem:?}"))?;
    project(id, file)
}

fn table(
    key: &str,
    mut value: Value,
) -> Result<(Project, Option<Board>), String> {
    let id = ProjectId::parse(key).ok_or_else(|| {
        String::from("the table's key is not a project id of 6 base 32 digits")
    })?;
    let board = value
        .as_table_mut()
        .and_then(|table| table.remove("status"))
        .map(|statuses| match statuses {
            Value::Array(entries) => crate::flow::project_board(entries),
            _ => Err(String::from("status is not a list of statuses")),
        })
        .transpose()?
        .map(|statuses| Board {
            project: id,
            statuses,
        });
    let file = File::deserialize(value)
        .map_err(|err| err.to_string().trim_end().replace('\n', ", "))?;
    file.backends
        .validate()
        .map_err(|problem| format!("{problem:?}"))?;
    project(id, file).map(|read| (read, board))
}

fn project(id: ProjectId, file: File) -> Result<Project, String> {
    Ok(Project {
        id,
        name: file.name,
        title: file.title,
        remote: file.remote,
        root: commit(file.root)?,
        profiles: file.profiles,
        provides: file.provides,
        backends: file.backends,
    })
}

fn commit(root: String) -> Result<String, String> {
    let hex = root
        .chars()
        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    (hex && matches!(root.len(), 40 | 64))
        .then_some(root)
        .ok_or_else(|| String::from("root is not a commit id"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn invalid_backend_references_are_refused_when_reading_project_configuration()
     {
        let text = r#"
name = "local"
title = "Local"
root = "fc27e50efb661d7ef4a45d3edbe0234ff0a6fbd5"
[backends.tracker]
adapter = ""
resource = "issues"
"#;
        assert!(super::parse("a1b2c3", text).is_err());
    }
}
