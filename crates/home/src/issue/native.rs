use alloc::collections::BTreeMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::prelude::*;
use crate::{IssueId, UnixMillis};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeIssue {
    pub title: String,
    pub issue_type: Option<String>,
    pub body: String,
    pub labels: Vec<String>,
    pub open: bool,
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub board: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueCreate {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    #[serde(rename = "type")]
    pub issue_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub id: IssueId,
    pub native: NativeIssue,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Openings {
    pub found: Vec<Opened>,
    pub newest: Option<UnixMillis>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueWrite {
    AddLabel(String),
    RemoveLabel(String),
    Title {
        from: String,
        to: String,
    },
    Body {
        from: String,
        to: String,
    },
    Close {
        reason: String,
        was: Option<String>,
    },
    Reopen {
        was: Option<String>,
    },
    IssueType {
        from: Option<String>,
        to: String,
    },
    Board {
        field: String,
        from: Option<String>,
        to: String,
    },
    Milestone {
        from: Option<String>,
        to: Option<String>,
    },
}

impl NativeIssue {
    #[must_use]
    pub fn revision(&self) -> String {
        fn field(hash: &mut Sha256, text: &str) {
            hash.update((text.len() as u64).to_be_bytes());
            hash.update(text.as_bytes());
        }
        let mut hash = Sha256::new();
        field(&mut hash, &self.title);
        field(&mut hash, &self.body);
        hash.update([u8::from(self.open), u8::from(self.reason.is_some())]);
        if let Some(reason) = &self.reason {
            field(&mut hash, reason);
        }
        if let Some(issue_type) = &self.issue_type {
            hash.update(b"type");
            field(&mut hash, issue_type);
        }
        let mut labels: Vec<_> = self.labels.iter().collect();
        labels.sort_unstable();
        for label in labels {
            field(&mut hash, label);
        }
        for (name, value) in &self.board {
            field(&mut hash, name);
            field(&mut hash, value);
        }
        if let Some(milestone) = &self.milestone {
            hash.update(b"milestone");
            field(&mut hash, milestone);
        }
        data_encoding::HEXLOWER.encode(&hash.finalize())
    }

    #[must_use]
    pub fn labelled(&self, name: &str) -> bool {
        self.labels.iter().any(|label| same_label(label, name))
    }
}

fn same_label(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

impl IssueWrite {
    #[must_use]
    pub fn holds(&self, issue: &NativeIssue) -> bool {
        match self {
            Self::AddLabel(name) => issue.labelled(name),
            Self::RemoveLabel(name) => !issue.labelled(name),
            Self::Title { to, .. } => issue.title == *to,
            Self::Body { to, .. } => issue.body == *to,
            Self::Close { .. } => !issue.open,
            Self::Reopen { .. } => issue.open,
            Self::IssueType { to, .. } => issue
                .issue_type
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(to)),
            Self::Board { field, to, .. } => {
                issue.board.get(field).is_some_and(|value| value == to)
            }
            Self::Milestone { to, .. } => issue.milestone == *to,
        }
    }

    #[must_use]
    pub fn undone(&self, issue: &NativeIssue) -> NativeIssue {
        let mut before = issue.clone();
        match self {
            Self::AddLabel(name) => {
                before.labels.retain(|label| !same_label(label, name));
            }
            Self::RemoveLabel(name) => before.labels.push(name.clone()),
            Self::Title { from, .. } => before.title.clone_from(from),
            Self::Body { from, .. } => before.body.clone_from(from),
            Self::Close { was, .. } => {
                before.open = true;
                before.reason.clone_from(was);
            }
            Self::Reopen { was } => {
                before.open = false;
                before.reason.clone_from(was);
            }
            Self::IssueType { from, .. } => before.issue_type.clone_from(from),
            Self::Board { field, from, .. } => match from {
                Some(value) => {
                    before.board.insert(field.clone(), value.clone());
                }
                None => {
                    before.board.remove(field);
                }
            },
            Self::Milestone { from, .. } => before.milestone.clone_from(from),
        }
        before
    }
}
