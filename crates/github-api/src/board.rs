use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use github::access::{AccessError, Repository};
use github::board::{
    FieldPlan, FieldWrite, SetUp, StatusField, StatusOption, View, Workflow,
};
use home::backend::Selection;
use home::layout::{HOME_FILE, Layout};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};

use crate::client::classify;
use crate::{Client, FleetResolver, HostCredentials};

const ADDED_PER_REQUEST: usize = 50;

const VIEW: &str = "query($board: ID!) { node(id: $board) { ... on ProjectV2 { url field(name: \"Status\") { ... on ProjectV2SingleSelectField { id options { id name color description } } } stage: field(name: \"Stage\") { ... on ProjectV2SingleSelectField { id options { id name color description } } } priority: field(name: \"Priority\") { ... on ProjectV2SingleSelectField { id options { id name color description } } } workflows(first: 50) { nodes { name enabled } } } } }";

const CREATE: &str = "mutation($owner: ID!, $repository: ID!, $title: String!) { createProjectV2(input: {ownerId: $owner, repositoryId: $repository, title: $title}) { projectV2 { id url } } }";

const FIELD: &str = "mutation($board: ID!, $name: String!, $options: [ProjectV2SingleSelectFieldOptionInput!]!) { createProjectV2Field(input: {projectId: $board, dataType: SINGLE_SELECT, name: $name, singleSelectOptions: $options}) { projectV2Field { ... on ProjectV2SingleSelectField { id } } } }";

const VALUES: &str = "query($ids: [ID!]!) { nodes(ids: $ids) { ... on Issue { id projectItems(first: 20) { nodes { project { id } fieldValues(first: 50) { nodes { ... on ProjectV2ItemFieldSingleSelectValue { name field { ... on ProjectV2SingleSelectField { name } } } } } } } } } }";

const ADD_FOR: &str = "mutation($board: ID!, $content: ID!, $field: String!) { addProjectV2ItemById(input: {projectId: $board, contentId: $content}) { item { id project { field(name: $field) { ... on ProjectV2SingleSelectField { id options { id name color description } } } } } } }";

const SET: &str = "mutation($board: ID!, $item: ID!, $field: ID!, $option: String!) { updateProjectV2ItemFieldValue(input: {projectId: $board, itemId: $item, fieldId: $field, value: {singleSelectOptionId: $option}}) { projectV2Item { id } } }";

const TYPES: &str = "query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { issueTypes(first: 25) { nodes { name } } } }";

const OPTIONS: &str = "mutation($field: ID!, $options: [ProjectV2SingleSelectFieldOptionInput!]!) { updateProjectV2Field(input: {fieldId: $field, singleSelectOptions: $options}) { projectV2Field { ... on ProjectV2SingleSelectField { id } } } }";

#[derive(Serialize)]
struct Request<'a, V> {
    query: &'a str,
    variables: V,
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Vec<Problem>,
}

#[derive(Deserialize)]
struct Problem {
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Vec<T>,
}

#[derive(Deserialize)]
struct Viewed {
    node: Option<Board>,
}

#[derive(Deserialize)]
struct Board {
    url: String,
    field: Option<StatusField>,
    stage: Option<StatusField>,
    priority: Option<StatusField>,
    workflows: Nodes<Workflow>,
}

#[derive(Deserialize)]
struct Valued {
    nodes: Vec<Option<ValuedIssue>>,
}

#[derive(Deserialize)]
struct ValuedIssue {
    id: String,
    #[serde(rename = "projectItems")]
    items: Nodes<Item>,
}

#[derive(Deserialize)]
struct Item {
    project: Identified,
    #[serde(rename = "fieldValues")]
    values: Nodes<Valuation>,
}

#[derive(Deserialize)]
struct Identified {
    id: String,
}

#[derive(Deserialize)]
struct Valuation {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    field: Option<Named>,
}

#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct Added {
    #[serde(rename = "addProjectV2ItemById")]
    add: AddedItem,
}

#[derive(Deserialize)]
struct AddedItem {
    item: BoardItem,
}

#[derive(Deserialize)]
struct BoardItem {
    id: String,
    project: ItemProject,
}

#[derive(Deserialize)]
struct ItemProject {
    field: Option<StatusField>,
}

#[derive(Deserialize)]
struct Typed {
    repository: Option<Types>,
}

#[derive(Deserialize)]
struct Types {
    #[serde(rename = "issueTypes")]
    types: Nodes<TypeName>,
}

#[derive(Deserialize)]
struct TypeName {
    name: String,
}

#[derive(Deserialize)]
struct Created {
    #[serde(rename = "createProjectV2")]
    create: CreatedProject,
}

#[derive(Deserialize)]
struct CreatedProject {
    #[serde(rename = "projectV2")]
    project: Made,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Made {
    pub id: String,
    pub url: String,
}

#[derive(Deserialize)]
struct Listed {
    node_id: String,
    pull_request: Option<IgnoredAny>,
}

#[derive(Serialize)]
struct OpenPage {
    state: &'static str,
    per_page: u8,
    page: u32,
}

impl Client {
    pub(crate) async fn graphql<V: Serialize + Sync, T: DeserializeOwned>(
        &self,
        query: &str,
        variables: V,
    ) -> Result<T, AccessError> {
        let reply: Envelope<T> = self
            .reader
            .post("/graphql", Some(&Request { query, variables }))
            .await
            .map_err(classify)?;
        if let Some(problem) = reply.errors.first() {
            return Err(github::board::graphql_failure(
                problem.kind.as_deref(),
            ));
        }
        reply.data.ok_or(AccessError::RequestFailed)
    }

    pub async fn board(&self, id: &str) -> Result<View, AccessError> {
        let viewed: Viewed =
            self.graphql(VIEW, BTreeMap::from([("board", id)])).await?;
        let board = viewed.node.ok_or(AccessError::RepositoryUnavailable)?;
        Ok(View {
            url: board.url,
            status: board.field,
            stage: board.stage,
            priority: board.priority,
            workflows: board.workflows.nodes,
        })
    }

    async fn create_board(
        &self,
        owner: &str,
        repository: &str,
        title: &str,
    ) -> Result<Made, AccessError> {
        let created: Created = self
            .graphql(
                CREATE,
                BTreeMap::from([
                    ("owner", owner),
                    ("repository", repository),
                    ("title", title),
                ]),
            )
            .await?;
        Ok(created.create.project)
    }

    async fn set_status_options(
        &self,
        field: &str,
        options: &[StatusOption],
    ) -> Result<(), AccessError> {
        #[derive(Serialize)]
        struct Variables<'a> {
            field: &'a str,
            options: &'a [StatusOption],
        }
        self.graphql::<_, IgnoredAny>(OPTIONS, Variables { field, options })
            .await
            .map(drop)
    }

    async fn create_field(
        &self,
        board: &str,
        name: &str,
        options: &[StatusOption],
    ) -> Result<(), AccessError> {
        #[derive(Serialize)]
        struct Variables<'a> {
            board: &'a str,
            name: &'a str,
            options: &'a [StatusOption],
        }
        self.graphql::<_, IgnoredAny>(
            FIELD,
            Variables {
                board,
                name,
                options,
            },
        )
        .await
        .map(drop)
    }

    pub(crate) async fn board_values(
        &self,
        board: &str,
        ids: &[&str],
    ) -> Result<BTreeMap<String, BTreeMap<String, String>>, AccessError> {
        let reply: Valued =
            self.graphql(VALUES, BTreeMap::from([("ids", ids)])).await?;
        Ok(reply
            .nodes
            .into_iter()
            .flatten()
            .map(|issue| {
                let values = issue
                    .items
                    .nodes
                    .into_iter()
                    .filter(|item| item.project.id == board)
                    .flat_map(|item| item.values.nodes)
                    .filter_map(|value| Some((value.field?.name?, value.name?)))
                    .collect();
                (issue.id, values)
            })
            .collect())
    }

    pub(crate) async fn set_board_field(
        &self,
        board: &str,
        content: &str,
        field: &str,
        to: &str,
    ) -> Result<(), AccessError> {
        let added: Added = self
            .graphql(
                ADD_FOR,
                BTreeMap::from([
                    ("board", board),
                    ("content", content),
                    ("field", field),
                ]),
            )
            .await?;
        let item = added.add.item;
        let Some((field, option)) = item.project.field.and_then(|field| {
            let option = field
                .options
                .into_iter()
                .find(|option| option.name == to)
                .and_then(|option| option.id)?;
            Some((field.id, option))
        }) else {
            return Err(AccessError::InvalidConfiguration);
        };
        self.graphql::<_, IgnoredAny>(
            SET,
            BTreeMap::from([
                ("board", board),
                ("item", item.id.as_str()),
                ("field", field.as_str()),
                ("option", option.as_str()),
            ]),
        )
        .await
        .map(drop)
    }

    pub(crate) async fn issue_types(&self) -> Result<Vec<String>, AccessError> {
        let reply: Typed = self
            .graphql(
                TYPES,
                BTreeMap::from([
                    ("owner", self.repository.owner()),
                    ("name", self.repository.name()),
                ]),
            )
            .await?;
        let types =
            reply.repository.ok_or(AccessError::RepositoryUnavailable)?;
        Ok(types
            .types
            .nodes
            .into_iter()
            .map(|named| named.name)
            .collect())
    }

    async fn add_items(
        &self,
        board: &str,
        content: &[String],
    ) -> Result<(), AccessError> {
        for chunk in content.chunks(ADDED_PER_REQUEST) {
            let mut variables =
                BTreeMap::from([(String::from("board"), board)]);
            let mut query = String::from("mutation($board: ID!");
            let mut body = String::new();
            for (at, id) in chunk.iter().enumerate() {
                let _declared = write!(query, ", $c{at}: ID!");
                let _added = write!(
                    body,
                    " i{at}: addProjectV2ItemById(input: {{projectId: $board, contentId: $c{at}}}) {{ item {{ id }} }}"
                );
                variables.insert(format!("c{at}"), id);
            }
            query.push_str(") {");
            query.push_str(&body);
            query.push_str(" }");
            self.graphql::<_, IgnoredAny>(&query, variables).await?;
        }
        Ok(())
    }

    async fn node_ids(&self) -> Result<(String, String), AccessError> {
        let metadata = self.metadata().await?;
        let repository =
            metadata.node_id.ok_or(AccessError::RepositoryUnavailable)?;
        let owner = metadata
            .owner
            .map(|owner| owner.node_id)
            .ok_or(AccessError::RepositoryUnavailable)?;
        Ok((owner, repository))
    }

    async fn open_issues(&self) -> Result<Vec<String>, AccessError> {
        let route = self.repository.issues_route();
        let mut found = Vec::new();
        for page in 1.. {
            let listed: Vec<Listed> = self
                .reader
                .get(
                    &route,
                    Some(&OpenPage {
                        state: "open",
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
                    .map(|issue| issue.node_id),
            );
            if !full {
                break;
            }
        }
        Ok(found)
    }
}

pub async fn set_up_board(
    catalog: &Path,
    project: &str,
    data: &Path,
    resolver: FleetResolver,
) -> Result<(String, u8), String> {
    set_up(
        catalog,
        project,
        &HostCredentials::with_fleet(data, resolver),
        github::mapping::AUTHORITY,
    )
    .await
}

pub async fn set_up(
    catalog: &Path,
    project: &str,
    credentials: &HostCredentials,
    endpoint: &str,
) -> Result<(String, u8), String> {
    let configuration = home_files::configuration(
        catalog,
        home::tracker::Issuers::new(&[github::ISSUER]),
    );
    let selected = github::configuration::selected(&configuration, project)?;
    let tracker = selected.tracker.ok_or_else(|| {
        format!("{} has no GitHub tracker", selected.project.name)
    })?;
    let repository = Repository::parse(&tracker.selection.resource)
        .map_err(failed("tracker"))?;
    let issues = credentials
        .connect_at(tracker.selection, endpoint)
        .map_err(failed("issues"))?;
    let boards = credentials
        .connect_board_at(&repository, endpoint)
        .map_err(failed("board"))?;
    let created = match &tracker.selection.board {
        Some(_) => None,
        None => Some(
            create(catalog, &configuration, selected.project, &issues, &boards)
                .await?,
        ),
    };
    let board = created
        .as_deref()
        .or(tracker.selection.board.as_deref())
        .unwrap_or_default();
    let view = boards.board(board).await.map_err(failed("board"))?;
    let status = view
        .status
        .as_ref()
        .ok_or_else(|| format!("board {} has no Status field", view.url))?;
    let sync = github::board::synced(
        tracker.flow.board(selected.project.id),
        &status.options,
    );
    if sync.changes(&status.options) {
        boards
            .set_status_options(&status.id, &sync.options)
            .await
            .map_err(failed("status options"))?;
    }
    let fields = github::board::field_plans(tracker.flow, &view);
    sync_fields(&boards, board, &fields).await?;
    let open = issues.open_issues().await.map_err(failed("open issues"))?;
    boards
        .add_items(board, &open)
        .await
        .map_err(failed("adding open issues"))?;
    let report = github::board::set_up_report(&SetUp {
        created: created.as_deref(),
        view: &view,
        sync: &sync,
        fields: &fields,
        added: open.len(),
    });
    Ok((report, 0))
}

async fn sync_fields(
    boards: &Client,
    board: &str,
    plans: &[FieldPlan],
) -> Result<(), String> {
    for plan in plans {
        match &plan.write {
            FieldWrite::Create => {
                boards
                    .create_field(board, plan.name, &plan.sync.options)
                    .await
            }
            FieldWrite::Update(field) => {
                boards.set_status_options(field, &plan.sync.options).await
            }
            FieldWrite::Keep => Ok(()),
        }
        .map_err(failed("board fields"))?;
    }
    Ok(())
}

async fn create(
    catalog: &Path,
    configuration: &home::flow::snapshot::Snapshot,
    project: &home::project::Project,
    issues: &Client,
    boards: &Client,
) -> Result<String, String> {
    if configuration.layout() != Layout::HomeFile {
        return Err(format!(
            "a board's id is kept in {HOME_FILE}, and this home has none"
        ));
    }
    let (owner, linked) =
        issues.node_ids().await.map_err(failed("repository"))?;
    let made = boards
        .create_board(&owner, &linked, &project.title)
        .await
        .map_err(failed("creating the board"))?;
    record(catalog, &project.id.to_string(), &made.id)?;
    Ok(made.id)
}

fn failed(step: &'static str) -> impl Fn(AccessError) -> String {
    move |error| format!("{step}: {error}")
}

fn record(catalog: &Path, project: &str, board: &str) -> Result<(), String> {
    let path = catalog.join(HOME_FILE);
    let unwritten = |error: std::io::Error| {
        format!(
            "{}: {error}; the new board {board} isn't recorded",
            path.display()
        )
    };
    let text = std::fs::read_to_string(&path).map_err(unwritten)?;
    let written = github::board::recorded(&text, project, board)?;
    std::fs::write(&path, written).map_err(unwritten)
}

pub async fn access_line(
    credentials: &HostCredentials,
    project: &str,
    selection: &Selection,
    endpoint: &str,
) -> (String, bool) {
    let viewed = viewed(credentials, selection, endpoint).await;
    github::board::access_report(
        project,
        viewed.as_ref().map(Option::as_ref).map_err(|error| *error),
    )
}

async fn viewed(
    credentials: &HostCredentials,
    selection: &Selection,
    endpoint: &str,
) -> Result<Option<View>, AccessError> {
    let repository = Repository::parse(&selection.resource)?;
    let client = credentials.connect_board_at(&repository, endpoint)?;
    match selection.board.as_deref() {
        Some(board) => client.board(board).await.map(Some),
        None => Ok(None),
    }
}
