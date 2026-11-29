use alloc::string::ToString;
use toml::{Table, Value};

use crate::flow::Flow;
use crate::layout::{self, HOME_FILE, PROJECTS};
use crate::prelude::*;
use crate::project::{self, Listing};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Configuration {
    pub home_file: Result<String, String>,
    pub retired: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Configured {
    pub flow: Result<Flow, String>,
    pub projects: Listing,
}

impl Configuration {
    #[must_use]
    pub const fn home_file(text: Result<String, String>) -> Self {
        Self {
            home_file: text,
            retired: Vec::new(),
        }
    }

    #[must_use]
    pub fn read(self) -> Configured {
        let mut configured = home_file(self.home_file);
        configured
            .projects
            .problems
            .extend(self.retired.iter().map(|path| layout::retired(path)));
        configured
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
