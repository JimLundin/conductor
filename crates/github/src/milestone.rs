use alloc::format;
use alloc::string::{String, ToString};
use home::milestone::{Due, Milestone, Record, State};
use serde::{Deserialize, Serialize};

use crate::access::Repository;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Native {
    pub number: u64,
    pub title: String,
    pub state: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub due_on: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Write<'a> {
    pub title: &'a str,
    pub state: &'static str,
    pub description: &'a str,
    pub due_on: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Assign {
    pub milestone: Option<u64>,
}

#[must_use]
pub fn route(repository: &Repository) -> String {
    format!(
        "/repos/{}/{}/milestones",
        repository.owner(),
        repository.name()
    )
}

pub fn record(native: Native) -> Result<Record, String> {
    let state = match native.state.as_str() {
        "open" => State::Open,
        "closed" => State::Closed,
        other => {
            return Err(format!(
                "milestone {:?} has the unknown state {other:?}",
                native.title
            ));
        }
    };
    let due = native
        .due_on
        .as_deref()
        .map(|stamp| {
            stamp.get(..10).and_then(Due::parse).ok_or_else(|| {
                format!(
                    "milestone {:?} is due on {stamp:?}, which isn't a date",
                    native.title
                )
            })
        })
        .transpose()?;
    Ok(Record {
        key: native.number.to_string(),
        milestone: Milestone {
            title: native.title,
            due,
            state,
            description: String::from(
                native.description.unwrap_or_default().trim(),
            ),
        },
    })
}

#[must_use]
pub fn write(milestone: &Milestone) -> Write<'_> {
    Write {
        title: &milestone.title,
        state: match milestone.state {
            State::Open => "open",
            State::Closed => "closed",
        },
        description: &milestone.description,
        due_on: milestone.due.map(|due| format!("{due}T00:00:00Z")),
    }
}

#[must_use]
pub fn numbered<'a>(
    held: impl IntoIterator<Item = &'a Native>,
    title: &str,
) -> Option<u64> {
    held.into_iter()
        .find(|native| native.title == title)
        .map(|native| native.number)
}
