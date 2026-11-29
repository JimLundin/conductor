use std::collections::BTreeMap;
use std::path::Path;

use github::access::{AccessError, Repository};
use github::board::FieldValue;
use github::migration::{Context, Found, Plan};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::client::classify;
use crate::{Client, FleetResolver, HostCredentials};

const READ_PER_REQUEST: usize = 50;

const ITEMS: &str = "query($ids: [ID!]!) { nodes(ids: $ids) { ... on Issue { projectItems(first: 20) { nodes { id project { id } fieldValues(first: 20) { nodes { ... on ProjectV2ItemFieldSingleSelectValue { name updatedAt field { ... on ProjectV2SingleSelectField { name } } } } } } } } } }";

const ADD: &str = "mutation($board: ID!, $content: ID!) { addProjectV2ItemById(input: {projectId: $board, contentId: $content}) { item { id } } }";

const SET: &str = "mutation($board: ID!, $item: ID!, $field: ID!, $option: String!) { updateProjectV2ItemFieldValue(input: {projectId: $board, itemId: $item, fieldId: $field, value: {singleSelectOptionId: $option}}) { projectV2Item { id } } }";

#[derive(Deserialize)]
struct Listed {
    number: u64,
    node_id: String,
    #[serde(default)]
    labels: Vec<Named>,
    #[serde(rename = "type", default)]
    issue_type: Option<Named>,
    pull_request: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Serialize)]
struct AllPage {
    state: &'static str,
    sort: &'static str,
    direction: &'static str,
    per_page: u8,
    page: u32,
}

#[derive(Serialize)]
struct LabelPage {
    per_page: u8,
    page: u32,
}

#[derive(Serialize)]
struct Ids<'a> {
    ids: &'a [&'a str],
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
    id: String,
    project: Project,
    #[serde(rename = "fieldValues")]
    values: Option<Nodes<FieldValue>>,
}

#[derive(Deserialize)]
struct Project {
    id: String,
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
struct Typed<'a> {
    #[serde(rename = "type")]
    issue_type: &'a str,
}

struct Issue {
    found: Found,
    node: String,
    item: Option<String>,
}

pub async fn migrate_labels(
    catalog: &Path,
    project: &str,
    data: &Path,
    resolver: FleetResolver,
    dry_run: bool,
) -> Result<(String, u8), String> {
    migrate(
        catalog,
        project,
        &HostCredentials::with_fleet(data, resolver),
        github::mapping::AUTHORITY,
        dry_run,
    )
    .await
}

pub async fn migrate(
    catalog: &Path,
    project: &str,
    credentials: &HostCredentials,
    endpoint: &str,
    dry_run: bool,
) -> Result<(String, u8), String> {
    let configuration = home_files::configuration(
        catalog,
        home::tracker::Issuers::new(&[github::ISSUER]),
    );
    let selected = github::configuration::selected(&configuration, project)?;
    let name = &selected.project.name;
    let tracker = selected
        .tracker
        .ok_or_else(|| format!("{name} has no GitHub tracker"))?;
    let board = tracker.selection.board.as_deref().ok_or_else(|| {
        format!(
            "{name} has no board yet; run `home project board {name}` first"
        )
    })?;
    let repository = Repository::parse(&tracker.selection.resource)
        .map_err(failed("tracker"))?;
    let issues = credentials
        .connect_at(tracker.selection, endpoint)
        .map_err(failed("issues"))?;
    let boards = credentials
        .connect_board_at(&repository, endpoint)
        .map_err(failed("board"))?;
    let view = boards.board(board).await.map_err(failed("board"))?;
    let types = issues.issue_types().await.map_err(failed("issue types"))?;
    let mut read = issues.all_issues().await.map_err(failed("issues"))?;
    boards
        .on_board(board, tracker.flow, selected.project.id, &mut read)
        .await
        .map_err(failed("board items"))?;
    let context = Context {
        flow: tracker.flow,
        config: &tracker.mapping,
        view: &view,
        types: &types,
    };
    let found: Vec<Found> =
        read.iter().map(|issue| issue.found.clone()).collect();
    let plans: Vec<Plan> =
        found.iter().map(|issue| context.plan(issue)).collect();
    let defined = issues.labels().await.map_err(failed("labels"))?;
    let deleted = context.unused(&defined, &found, &plans);
    if !dry_run {
        for (issue, plan) in read.iter().zip(&plans) {
            carry_out(&issues, &boards, board, issue, plan)
                .await
                .map_err(|error| format!("#{}: {error}", plan.number))?;
        }
        for label in &deleted {
            issues
                .delete_label(label)
                .await
                .map_err(|error| format!("label {label}: {error}"))?;
        }
    }
    Ok((
        github::migration::report(name, &plans, &deleted, dry_run),
        0,
    ))
}

async fn carry_out(
    issues: &Client,
    boards: &Client,
    board: &str,
    issue: &Issue,
    plan: &Plan,
) -> Result<(), AccessError> {
    if !plan.sets.is_empty() {
        let item = match &issue.item {
            Some(item) => item.clone(),
            None => boards.add_item(board, &issue.node).await?,
        };
        for set in &plan.sets {
            boards
                .graphql::<_, IgnoredAny>(
                    SET,
                    BTreeMap::from([
                        ("board", board),
                        ("item", item.as_str()),
                        ("field", set.field_id.as_str()),
                        ("option", set.option_id.as_str()),
                    ]),
                )
                .await?;
        }
    }
    let route = format!("{}/{}", issues.repository.issues_route(), plan.number);
    if let Some(issue_type) = &plan.issue_type {
        issues
            .reader
            .patch::<IgnoredAny, _, _>(&route, Some(&Typed { issue_type }))
            .await
            .map_err(classify)?;
    }
    for label in &plan.removed {
        let encoded = utf8_percent_encode(label, NON_ALPHANUMERIC);
        issues
            .reader
            .delete::<IgnoredAny, _, _>(
                format!("{route}/labels/{encoded}"),
                None::<&()>,
            )
            .await
            .map_err(classify)?;
    }
    Ok(())
}

impl Client {
    async fn all_issues(&self) -> Result<Vec<Issue>, AccessError> {
        let route = self.repository.issues_route();
        let mut found = Vec::new();
        for page in 1.. {
            let listed: Vec<Listed> = self
                .reader
                .get(
                    &route,
                    Some(&AllPage {
                        state: "all",
                        sort: "created",
                        direction: "asc",
                        per_page: 100,
                        page,
                    }),
                )
                .await
                .map_err(classify)?;
            let full = listed.len() == 100;
            found.extend(
                listed
                    .into_iter()
                    .filter(|issue| issue.pull_request.is_none())
                    .map(|issue| Issue {
                        found: Found {
                            number: issue.number,
                            labels: issue
                                .labels
                                .into_iter()
                                .map(|label| label.name)
                                .collect(),
                            issue_type: issue
                                .issue_type
                                .map(|named| named.name),
                            board: BTreeMap::new(),
                        },
                        node: issue.node_id,
                        item: None,
                    }),
            );
            if !full {
                break;
            }
        }
        Ok(found)
    }

    async fn on_board(
        &self,
        board: &str,
        flow: &home::flow::Flow,
        project: home::ProjectId,
        issues: &mut [Issue],
    ) -> Result<(), AccessError> {
        for chunk in issues.chunks_mut(READ_PER_REQUEST) {
            let ids: Vec<&str> =
                chunk.iter().map(|issue| issue.node.as_str()).collect();
            let read: Read = self.graphql(ITEMS, Ids { ids: &ids }).await?;
            if read.nodes.len() != chunk.len() {
                return Err(AccessError::RequestFailed);
            }
            for (issue, node) in chunk.iter_mut().zip(read.nodes) {
                let Some(item) = node
                    .and_then(|issue_node| issue_node.items)
                    .and_then(|items| {
                        items
                            .nodes
                            .into_iter()
                            .find(|item| item.project.id == board)
                    })
                else {
                    continue;
                };
                issue.found.board = github::board::held(
                    flow.board(project),
                    item.values.map_or_default(|values| values.nodes),
                )
                .values;
                issue.item = Some(item.id);
            }
        }
        Ok(())
    }

    async fn add_item(
        &self,
        board: &str,
        content: &str,
    ) -> Result<String, AccessError> {
        let added: Added = self
            .graphql(
                ADD,
                BTreeMap::from([("board", board), ("content", content)]),
            )
            .await?;
        Ok(added.add.item.id)
    }

    async fn labels(&self) -> Result<Vec<String>, AccessError> {
        let route = self.labels_route();
        let mut found = Vec::new();
        for page in 1.. {
            let listed: Vec<Named> = self
                .reader
                .get(
                    &route,
                    Some(&LabelPage {
                        per_page: 100,
                        page,
                    }),
                )
                .await
                .map_err(classify)?;
            let full = listed.len() == 100;
            found.extend(listed.into_iter().map(|label| label.name));
            if !full {
                break;
            }
        }
        Ok(found)
    }

    async fn delete_label(&self, name: &str) -> Result<(), AccessError> {
        let label = utf8_percent_encode(name, NON_ALPHANUMERIC);
        let sent = self
            .reader
            ._delete(format!("{}/{label}", self.labels_route()), None::<&()>)
            .await
            .map_err(classify)?;
        octocrab::map_github_error(sent)
            .await
            .map(drop)
            .map_err(classify)
    }

    fn labels_route(&self) -> String {
        format!(
            "/repos/{}/{}/labels",
            self.repository.owner(),
            self.repository.name()
        )
    }
}

fn failed(step: &'static str) -> impl Fn(AccessError) -> String {
    move |error| format!("{step}: {error}")
}
