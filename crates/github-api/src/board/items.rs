use std::collections::BTreeMap;

use github::access::AccessError;
use github::board::{FieldValue, Held, StatusField};
use home::ProjectId;
use home::flow::Flow;
use home::issue::{ReadFailure, SendFailure};
use serde::{Deserialize, Serialize};

use crate::Client;

const READ: &str = "query($ids: [ID!]!) { nodes(ids: $ids) { ... on Issue { projectItems(first: 20) { nodes { project { id } fieldValues(first: 20) { nodes { ... on ProjectV2ItemFieldSingleSelectValue { name updatedAt field { ... on ProjectV2SingleSelectField { name } } } } } } } } } }";

const FIND: &str = "query($owner: String!, $name: String!, $number: Int!, $board: ID!, $field: String!) { repository(owner: $owner, name: $name) { issue(number: $number) { id projectItems(first: 20) { nodes { id project { id } } } } } node(id: $board) { ... on ProjectV2 { field(name: $field) { ... on ProjectV2SingleSelectField { id options { id name color description } } } } } }";

const ADD: &str = "mutation($board: ID!, $content: ID!) { addProjectV2ItemById(input: {projectId: $board, contentId: $content}) { item { id } } }";

const SET: &str = "mutation($board: ID!, $item: ID!, $field: ID!, $option: String!) { updateProjectV2ItemFieldValue(input: {projectId: $board, itemId: $item, fieldId: $field, value: {singleSelectOptionId: $option}}) { projectV2Item { id } } }";

pub struct Items {
    pub(crate) client: Client,
    pub(crate) id: String,
}

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}

#[derive(Deserialize)]
struct Read {
    nodes: Vec<Option<OnBoards>>,
}

#[derive(Deserialize)]
struct OnBoards {
    #[serde(rename = "projectItems")]
    items: Option<Nodes<Item>>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(default)]
    id: Option<String>,
    project: Project,
    #[serde(rename = "fieldValues", default)]
    values: Option<Nodes<FieldValue>>,
}

#[derive(Deserialize)]
struct Project {
    id: String,
}

#[derive(Deserialize)]
struct Found {
    repository: Option<Repository>,
    node: Option<Fielded>,
}

#[derive(Deserialize)]
struct Repository {
    issue: Option<Content>,
}

#[derive(Deserialize)]
struct Content {
    id: String,
    #[serde(rename = "projectItems")]
    items: Nodes<Item>,
}

#[derive(Deserialize)]
struct Fielded {
    field: Option<StatusField>,
}

#[derive(Deserialize)]
struct Added {
    #[serde(rename = "addProjectV2ItemById")]
    add: AddedItem,
}

#[derive(Deserialize)]
struct AddedItem {
    item: Made,
}

#[derive(Deserialize)]
struct Made {
    id: String,
}

#[derive(Serialize)]
struct Ids<'a> {
    ids: &'a [&'a str],
}

#[derive(Serialize)]
struct Find<'a> {
    owner: &'a str,
    name: &'a str,
    number: u64,
    board: &'a str,
    field: &'a str,
}

impl Items {
    pub(crate) async fn held(
        &self,
        issues: &[&str],
        flow: &Flow,
        project: ProjectId,
    ) -> Result<Vec<Held>, ReadFailure> {
        if issues.is_empty() {
            return Ok(Vec::new());
        }
        let read: Read = self
            .client
            .graphql(READ, Ids { ids: issues })
            .await
            .map_err(github::access::read_failure)?;
        if read.nodes.len() != issues.len() {
            return Err(ReadFailure::InvalidResponse);
        }
        Ok(read
            .nodes
            .into_iter()
            .map(|node| {
                node.and_then(|issue| issue.items)
                    .and_then(|items| {
                        items
                            .nodes
                            .into_iter()
                            .find(|item| item.project.id == self.id)
                    })
                    .map_or_default(|item| {
                        github::board::held(
                            flow.board(project),
                            item.values.map_or_default(|values| values.nodes),
                        )
                    })
            })
            .collect())
    }

    pub(crate) async fn set(
        &self,
        number: u64,
        field: &str,
        to: &str,
    ) -> Result<(), SendFailure> {
        let repository = &self.client.repository;
        let found: Found = self
            .client
            .graphql(
                FIND,
                Find {
                    owner: repository.owner(),
                    name: repository.name(),
                    number,
                    board: &self.id,
                    field,
                },
            )
            .await
            .map_err(unsent)?;
        let issue = found
            .repository
            .and_then(|repository| repository.issue)
            .ok_or(SendFailure::Rejected(ReadFailure::Deleted))?;
        let options = found
            .node
            .and_then(|board| board.field)
            .ok_or(SendFailure::Rejected(ReadFailure::InvalidConfiguration))?;
        let option = github::board::option_for(&options.options, to)
            .and_then(|option| option.id.clone())
            .ok_or(SendFailure::Rejected(ReadFailure::InvalidConfiguration))?;
        let on_board = issue
            .items
            .nodes
            .into_iter()
            .find(|item| item.project.id == self.id)
            .and_then(|item| item.id);
        let item = if let Some(item) = on_board {
            item
        } else {
            let added: Added = self
                .client
                .graphql(
                    ADD,
                    BTreeMap::from([
                        ("board", self.id.as_str()),
                        ("content", issue.id.as_str()),
                    ]),
                )
                .await
                .map_err(unsent)?;
            added.add.item.id
        };
        self.client
            .graphql::<_, serde::de::IgnoredAny>(
                SET,
                BTreeMap::from([
                    ("board", self.id.as_str()),
                    ("item", item.as_str()),
                    ("field", options.id.as_str()),
                    ("option", option.as_str()),
                ]),
            )
            .await
            .map(drop)
            .map_err(unsent)
    }
}

const fn unsent(error: AccessError) -> SendFailure {
    match error {
        AccessError::RequestFailed => SendFailure::Unknown,
        refused => SendFailure::Rejected(github::access::read_failure(refused)),
    }
}
