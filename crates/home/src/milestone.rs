use alloc::collections::BTreeMap;
use alloc::string::ToString;
use core::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};
use toml::Value;

use crate::flow::Flow;
use crate::issue::Issue;
use crate::issue::body::Body;
use crate::issue::document::Document;
use crate::prelude::*;
use crate::{ProjectId, Slug, UnixSecs};

pub mod membership;

pub use membership::Tally;

pub const LIST: &str = "home milestone list <project>";
pub const NEW: &str =
    "home milestone new <project> <title> [due=<YYYY-MM-DD>] [--file <path>]";
pub const SHOW: &str = "home milestone show <project> <title>";
pub const CLOSE: &str = "home milestone close <project> <title> <reason>...";

const STATE: &str = "state";
const DUE: &str = "due";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Milestone {
    pub title: String,
    pub due: Option<Due>,
    pub state: State,
    pub description: String,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "MilestoneState")]
pub enum State {
    Open,
    Closed,
}

impl State {
    const fn word(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Due {
    year: u16,
    month: u8,
    day: u8,
}

impl Due {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let (Some(year), Some(month), Some(day), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let digits = |part: &str, length: usize| {
            (part.len() == length && part.bytes().all(|b| b.is_ascii_digit()))
                .then_some(())
        };
        digits(year, 4)?;
        digits(month, 2)?;
        digits(day, 2)?;
        Self::of(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
    }

    fn of(year: u16, month: u8, day: u8) -> Option<Self> {
        let named = time::Month::try_from(month).ok()?;
        time::Date::from_calendar_date(i32::from(year), named, day).ok()?;
        Some(Self { year, month, day })
    }
}

impl fmt::Display for Due {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Serialize for Due {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        out.collect_str(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub key: String,
    pub milestone: Milestone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listing {
    pub milestones: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    #[serde(flatten)]
    pub milestone: Milestone,
    #[serde(flatten)]
    pub tally: Tally,
}

impl Listing {
    #[must_use]
    pub fn of(
        mut records: Vec<Record>,
        tallies: &BTreeMap<String, Tally>,
    ) -> Self {
        ordered(&mut records);
        Self {
            milestones: records
                .into_iter()
                .map(|record| Entry {
                    tally: tallies
                        .get(&record.milestone.title)
                        .copied()
                        .unwrap_or_default(),
                    milestone: record.milestone,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "MilestoneProgress")]
pub struct Progress {
    pub title: String,
    pub due: Option<String>,
    pub state: State,
    pub open: u64,
    pub closed: u64,
}

#[must_use]
pub fn progress(
    records: Vec<Record>,
    flow: Option<&Flow>,
    issues: &[Issue],
    project: ProjectId,
) -> Vec<Progress> {
    let tallies = flow.map_or_else(BTreeMap::new, |known| {
        membership::tallied(known, issues, project)
    });
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    Listing::of(records, &tallies)
        .milestones
        .into_iter()
        .map(|Entry { milestone, tally }| Progress {
            title: milestone.title,
            due: milestone.due.map(|due| due.to_string()),
            state: milestone.state,
            open: count(tally.open),
            closed: count(tally.closed),
        })
        .collect()
}

pub fn ordered(records: &mut [Record]) {
    records.sort_by(|one, other| {
        let place = |record: &Record| {
            (record.milestone.due.is_none(), record.milestone.due)
        };
        place(one)
            .cmp(&place(other))
            .then_with(|| one.milestone.title.cmp(&other.milestone.title))
    });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked<'a> {
    List {
        project: &'a str,
    },
    New {
        project: &'a str,
        title: &'a str,
        due: Option<Due>,
        file: Option<&'a str>,
    },
    Show {
        project: &'a str,
        title: &'a str,
    },
    Close {
        project: &'a str,
        title: &'a str,
        reason: String,
    },
}

impl Asked<'_> {
    #[must_use]
    pub const fn project(&self) -> &str {
        match self {
            Self::List { project }
            | Self::New { project, .. }
            | Self::Show { project, .. }
            | Self::Close { project, .. } => project,
        }
    }
}

#[must_use]
pub fn asked(args: &[String]) -> Option<Result<Asked<'_>, &'static str>> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let ["milestone", command, rest @ ..] = words.as_slice() else {
        return None;
    };
    Some(match (*command, rest) {
        ("list", [project]) => Ok(Asked::List { project }),
        ("new", [project, title, options @ ..]) if !title.is_empty() => {
            opening(project, title, options).ok_or(NEW)
        }
        ("new", _) => Err(NEW),
        ("show", [project, title]) => Ok(Asked::Show { project, title }),
        ("show", _) => Err(SHOW),
        ("close", [project, title, first, more @ ..]) => Ok(Asked::Close {
            project,
            title,
            reason: core::iter::once(*first)
                .chain(more.iter().copied())
                .collect::<Vec<&str>>()
                .join(" "),
        }),
        ("close", _) => Err(CLOSE),
        _ => Err(LIST),
    })
}

fn opening<'a>(
    project: &'a str,
    title: &'a str,
    mut options: &[&'a str],
) -> Option<Asked<'a>> {
    let (mut due, mut file) = (None, None);
    while !options.is_empty() {
        options = match options {
            [pair, rest @ ..] if pair.starts_with("due=") && due.is_none() => {
                due = Some(Due::parse(pair.strip_prefix("due=")?)?);
                rest
            }
            ["--file", path, rest @ ..] if file.is_none() => {
                file = Some(*path);
                rest
            }
            _ => return None,
        };
    }
    Some(Asked::New {
        project,
        title,
        due,
        file,
    })
}

pub fn opened(
    project: &str,
    held: &[Record],
    title: &str,
    due: Option<Due>,
    description: &str,
) -> Result<Milestone, String> {
    let trimmed = title.trim();
    if held.iter().any(|record| record.milestone.title == trimmed) {
        return Err(format!("{project} already has a milestone {trimmed:?}"));
    }
    Ok(Milestone {
        title: String::from(trimmed),
        due,
        state: State::Open,
        description: String::from(description.trim_end()),
    })
}

pub fn named<'a>(
    project: &str,
    held: &'a [Record],
    title: &str,
) -> Result<&'a Record, String> {
    held.iter()
        .find(|record| record.milestone.title == title)
        .ok_or_else(|| {
            let mut ordered_held = held.to_vec();
            ordered(&mut ordered_held);
            let known = ordered_held
                .iter()
                .map(|record| format!("{:?}", record.milestone.title))
                .collect::<Vec<String>>();
            if known.is_empty() {
                format!("{project} has no milestones, so none is {title:?}")
            } else {
                format!(
                    "{project} has no milestone {title:?}; its milestones are {}",
                    known.join(", ")
                )
            }
        })
}

pub fn closed(record: &Record) -> Result<Record, String> {
    if record.milestone.state == State::Closed {
        return Err(format!(
            "milestone {:?} is already closed",
            record.milestone.title
        ));
    }
    let mut closing = record.clone();
    closing.milestone.state = State::Closed;
    Ok(closing)
}

#[must_use]
pub fn opening_message(milestone: &Milestone) -> String {
    format!("Open milestone {}", milestone.title)
}

#[must_use]
pub fn closing_message(milestone: &Milestone, reason: &str) -> String {
    format!("Close milestone {}: {}", milestone.title, reason.trim())
}

#[must_use]
pub fn fresh(
    now: UnixSecs,
    draws: &crate::Draws,
    held: &[Record],
) -> Option<Slug> {
    crate::issue::storage::slugs(now, draws).find(|slug| {
        let text = slug.to_string();
        held.iter().all(|record| record.key != text)
    })
}

#[must_use]
pub fn encode(milestone: &Milestone) -> String {
    let mut front = Vec::from([
        (
            String::from(crate::issue::TITLE),
            Value::String(milestone.title.clone()).to_string(),
        ),
        (
            String::from(STATE),
            Value::String(String::from(milestone.state.word())).to_string(),
        ),
    ]);
    if let Some(due) = milestone.due {
        front.push((String::from(DUE), due.to_string()));
    }
    let body = if milestone.description.is_empty() {
        String::new()
    } else {
        format!("\n{}\n", milestone.description)
    };
    Document::new(&front, Body::of(&body)).text()
}

pub fn decode(text: &str) -> Result<Milestone, String> {
    let document = Document::of(text)?;
    let mut front = document.front_matter()?;
    let title = front
        .title
        .filter(|title| !title.trim().is_empty())
        .ok_or_else(|| String::from("it has no title"))?;
    let state = match front.rest.remove(STATE) {
        Some(Value::String(word)) if word == "open" => State::Open,
        Some(Value::String(word)) if word == "closed" => State::Closed,
        _ => return Err(String::from("its state is neither open nor closed")),
    };
    let due = match front.rest.remove(DUE) {
        None => None,
        Some(Value::Datetime(date)) => Some(
            date.date
                .filter(|_| date.time.is_none() && date.offset.is_none())
                .and_then(|day| Due::of(day.year, day.month, day.day))
                .ok_or_else(|| String::from("its due date isn't a date"))?,
        ),
        Some(_) => return Err(String::from("its due date isn't a date")),
    };
    Ok(Milestone {
        title,
        due,
        state,
        description: String::from(document.body.text().trim()),
    })
}

#[cfg(test)]
mod tests;
