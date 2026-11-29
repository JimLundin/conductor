use alloc::string::ToString;
use toml::{Table, Value};

use crate::flow::Flow;
use crate::layout::{HOME_FILE, Layout, PROJECTS};
use crate::prelude::*;
use crate::project::{self, Listing};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Configuration {
    HomeFile(Result<String, String>),
    Folders {
        flow: Result<String, String>,
        projects: Vec<(String, Result<String, String>)>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Configured {
    pub layout: Layout,
    pub flow: Result<Flow, String>,
    pub projects: Listing,
}

impl Configuration {
    #[must_use]
    pub const fn layout(&self) -> Layout {
        match self {
            Self::HomeFile(_) => Layout::HomeFile,
            Self::Folders { .. } => Layout::Folders,
        }
    }

    #[must_use]
    pub fn read(self) -> Configured {
        match self {
            Self::HomeFile(text) => home_file(text),
            Self::Folders { flow, projects } => folders(flow, projects),
        }
    }
}

fn folders(
    flow: Result<String, String>,
    projects: Vec<(String, Result<String, String>)>,
) -> Configured {
    Configured {
        layout: Layout::Folders,
        flow: flow
            .and_then(|text| crate::flow::load(&text))
            .map_err(|problem| format!("{}: {problem}", crate::flow::PATH)),
        projects: project::listed(projects),
    }
}

fn home_file(text: Result<String, String>) -> Configured {
    let read = text.and_then(|read| {
        toml::from_str::<Table>(&read).map_err(|err| err.to_string())
    });
    let (flow, projects) = match read {
        Ok(mut table) => {
            let mut projects = tables(table.remove(PROJECTS));
            let boards = core::mem::take(&mut projects.boards);
            let flow = crate::flow::decoded(Value::Table(table))
                .map(|shared| Flow { boards, ..shared });
            (flow, projects)
        }
        Err(problem) => (Err(problem), Listing::default()),
    };
    Configured {
        layout: Layout::HomeFile,
        flow: flow.map_err(|problem| format!("{HOME_FILE}: {problem}")),
        projects,
    }
}

fn tables(projects: Option<Value>) -> Listing {
    match projects {
        None => Listing::default(),
        Some(Value::Table(table)) => {
            project::tabled(table.into_iter().collect())
        }
        Some(_) => Listing {
            projects: Vec::new(),
            boards: Vec::new(),
            problems: Vec::from([format!(
                "{HOME_FILE}: {PROJECTS} is not a table of projects by id"
            )]),
        },
    }
}
