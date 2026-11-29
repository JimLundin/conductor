use home::backend::Backends;
use std::collections::BTreeMap;

use home::flow::command::{Change, Mutation};
use home::issue::body::Body;
use home::issue::{Datum, Issue, Lookup, NativeIssue, Observation};
use home::milestone::{Listing, Record, State, membership};
use home::operations::Handle;
use home::{IssueKey, ProjectId, Slug, UnixMillis};
use home_store::MilestoneStore;
use project_runtime::operations::Operations;
use project_runtime::{IssueEdit, Registry, WriteError};
use serde_json::{Value, json};

use super::board::{FLOW, Home, rest, sent};
use super::tracking::issue;
use super::{Exchange, exchanges, off_board};

const MILESTONES: &str =
    "/repos/owner/work/milestones?state=all&per_page=100&page=1";
const SPEC: &str = "/repos/owner/work/issues/146";
const TASK: &str = "/repos/owner/work/issues/147";
const OTHER: &str = "/repos/owner/work/issues/148";

struct Tracked {
    _home: Home,
    milestones: Box<dyn MilestoneStore + Send + Sync>,
    operations: Operations,
    registry: Registry,
    backends: Backends,
    project: ProjectId,
}

impl Tracked {
    fn new(base: &str) -> anyhow::Result<Self> {
        let home = Home::new("board = \"PVT_work\"\n", "")?;
        let snapshot = home_files::configuration(
            home.catalog.path(),
            home::tracker::Issuers::new(&[github::ISSUER]),
        );
        let project = snapshot
            .project("work")
            .ok_or_else(|| anyhow::anyhow!("no project"))?;
        let connection = crate::canvases::connect_with(
            home.data.path(),
            &snapshot,
            project,
            home.credentials(),
            base,
        )
        .map_err(anyhow::Error::msg)?;
        let reader = connection.connector.connect()?;
        let mut registry = Registry::default();
        registry
            .register_tracker(reader.registration, reader.tracker)
            .map_err(|refusal| anyhow::anyhow!("{refusal:?}"))?;
        Ok(Self {
            operations: Operations::adopt(home.data.path(), || Ok([7; 32]))?,
            milestones: connection.milestones,
            registry,
            backends: project.backends.clone(),
            project: project.id,
            _home: home,
        })
    }

    async fn set(
        &self,
        seen: &NativeIssue,
        title: &str,
    ) -> Result<NativeIssue, WriteError> {
        self.set_as(1, seen, title).await
    }

    async fn set_as(
        &self,
        edit: u128,
        seen: &NativeIssue,
        title: &str,
    ) -> Result<NativeIssue, WriteError> {
        self.registry
            .project(&self.backends)
            .edit_issue(
                &self.operations,
                Handle {
                    owner: [7; 32],
                    id: home::issue::EditId(edit),
                },
                IssueEdit {
                    issue: Lookup {
                        project: self.project,
                        id: github::ISSUER
                            .read("146")
                            .ok_or(WriteError::Invalid)?,
                    },
                    seen: seen.revision(),
                    mutations: Vec::from([milestoned(title)]),
                },
            )
            .await
    }

    fn key(&self, number: u64) -> anyhow::Result<IssueKey> {
        Ok(IssueKey {
            project: self.project,
            id: github::ISSUER
                .read(&number.to_string())
                .ok_or_else(|| anyhow::anyhow!("no issue {number}"))?,
        })
    }

    fn work(
        &self,
        number: u64,
        kind: &str,
        milestone: Option<&str>,
        parent: Option<u64>,
    ) -> anyhow::Result<Issue> {
        let key = self.key(number)?;
        let mut links = BTreeMap::new();
        if let Some(spec) = parent {
            links.insert(String::from("parent"), Vec::from([self.key(spec)?]));
        }
        Ok(Issue {
            id: key.id,
            project: key.project,
            created: Some(UnixMillis(1000)),
            title: String::from("Native issue"),
            kind: String::from(kind),
            status: String::from("open"),
            stage: None,
            fields: milestone
                .map(|title| {
                    (
                        String::from("milestone"),
                        Datum::Text(String::from(title)),
                    )
                })
                .into_iter()
                .collect(),
            links,
            body: String::new(),
            sections: Vec::new(),
            checklist: Vec::new(),
            log: Vec::new(),
            notes: Vec::new(),
            branch: String::new(),
            canvases: Vec::new(),
        })
    }

    async fn follow(
        &self,
        issues: &[Issue],
        changed: &Issue,
        created: bool,
        mutations: Vec<Mutation>,
    ) -> anyhow::Result<Result<(), WriteError>> {
        let flow = home::flow::load(FLOW).map_err(anyhow::Error::msg)?;
        let change = Change {
            observation: Observation::mapped(
                changed.clone(),
                Body::of("Visible human text"),
            ),
            created,
            mutations,
        };
        let followers = membership::followers(&flow, issues, &change)
            .into_iter()
            .map(|follower| {
                (
                    Lookup {
                        project: follower.issue.project,
                        id: follower.issue.id.clone(),
                    },
                    follower.title.map(String::from),
                )
            })
            .collect();
        Ok(self
            .registry
            .project(&self.backends)
            .follow_milestones(&self.operations, followers)
            .await)
    }

    fn parented(&self, spec: u64) -> anyhow::Result<Mutation> {
        Ok(Mutation::Relate {
            relation: String::from("parent"),
            many: false,
            targets: Vec::from([self.key(spec)?]),
        })
    }
}

fn milestoned(title: &str) -> Mutation {
    Mutation::Set {
        field: String::from("milestone"),
        value: Datum::Text(String::from(title)),
    }
}

fn milestone(number: u64, title: &str) -> Value {
    json!({
        "url": format!("{{api}}/repos/owner/work/milestones/{number}"),
        "html_url": format!("https://github.com/owner/work/milestone/{number}"),
        "labels_url": format!("{{api}}/repos/owner/work/milestones/{number}/labels"),
        "id": 9000 + number, "node_id": format!("MI_{number}"),
        "number": number, "state": "open", "title": title,
        "description": null, "open_issues": 0, "closed_issues": 0,
        "created_at": "2026-01-01T12:00:00Z", "updated_at": "2026-01-01T12:00:00Z",
        "closed_at": null, "due_on": null
    })
}

fn held() -> Value {
    let mut tables = milestone(1, "1. Tables");
    tables["description"] = json!("Read the game's tables\n");
    let mut loading = milestone(2, "2. Loading");
    loading["state"] = json!("closed");
    let mut slice = milestone(3, "3. Owned playable slice");
    slice["due_on"] = json!("2026-12-01T08:00:00Z");
    json!([loading, slice, tables])
}

fn on(number: u64, title: Option<&str>) -> Value {
    let mut value = issue(number, 9000 + number);
    value["milestone"] =
        title.map_or(Value::Null, |named| milestone(number % 3 + 1, named));
    value
}

fn native(title: Option<&str>) -> NativeIssue {
    NativeIssue {
        title: String::from("Native issue"),
        issue_type: None,
        body: String::from("Visible human text"),
        labels: Vec::new(),
        open: true,
        reason: None,
        board: std::collections::BTreeMap::new(),
        milestone: title.map(String::from),
    }
}

fn writes(bodies: &[hyper::body::Bytes]) -> anyhow::Result<Vec<Value>> {
    Ok(sent(bodies)?
        .into_iter()
        .filter(|body| body.get("query").is_none())
        .collect())
}

fn patch(path: &'static str, reply: &Value) -> Exchange {
    Exchange {
        method: "PATCH",
        ..rest(path, reply)
    }
}

#[tokio::test]
async fn milestone_list_reads_each_native_milestone_with_its_title_due_date_state_and_description()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![rest(MILESTONES, &held())]).await?;
    let tracked = Tracked::new(&base)?;
    let records = tracked.milestones.milestones(tracked.project).await;
    served.await??;
    let listing = Listing::of(
        records.map_err(anyhow::Error::msg)?,
        &std::collections::BTreeMap::new(),
    );
    assert_eq!(
        serde_json::to_value(&listing)?,
        json!({"milestones": [
            {"title": "3. Owned playable slice", "due": "2026-12-01", "state": "open",
             "description": "", "open": 0, "closed": 0},
            {"title": "1. Tables", "due": null, "state": "open",
             "description": "Read the game's tables", "open": 0, "closed": 0},
            {"title": "2. Loading", "due": null, "state": "closed",
             "description": "", "open": 0, "closed": 0},
        ]})
    );
    Ok(())
}

#[tokio::test]
async fn setting_a_spec_s_milestone_sets_the_spec_s_native_milestone()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(SPEC, &on(146, None)),
        off_board(1),
        rest(MILESTONES, &held()),
        patch(SPEC, &on(146, Some("1. Tables"))),
        rest(SPEC, &on(146, Some("1. Tables"))),
        off_board(1),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let written = tracked.set(&native(None), "1. Tables").await?;
    assert_eq!(written.milestone.as_deref(), Some("1. Tables"));
    assert_eq!(writes(&served.await??)?, [json!({"milestone": 1})]);
    Ok(())
}

#[tokio::test]
async fn moving_a_spec_to_another_milestone_moves_its_native_milestone()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(SPEC, &on(146, Some("1. Tables"))),
        off_board(1),
        rest(MILESTONES, &held()),
        patch(SPEC, &on(146, Some("3. Owned playable slice"))),
        rest(SPEC, &on(146, Some("3. Owned playable slice"))),
        off_board(1),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let written = tracked
        .set(&native(Some("1. Tables")), "3. Owned playable slice")
        .await?;
    assert_eq!(
        written.milestone.as_deref(),
        Some("3. Owned playable slice")
    );
    assert_eq!(writes(&served.await??)?, [json!({"milestone": 3})]);
    Ok(())
}

#[tokio::test]
async fn clearing_a_spec_s_milestone_clears_the_spec_s_native_milestone()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(SPEC, &on(146, Some("1. Tables"))),
        off_board(1),
        patch(SPEC, &on(146, None)),
        rest(SPEC, &on(146, None)),
        off_board(1),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let written = tracked.set(&native(Some("1. Tables")), "").await?;
    assert_eq!(written.milestone, None);
    assert_eq!(writes(&served.await??)?, [json!({"milestone": null})]);
    Ok(())
}

#[tokio::test]
async fn a_task_opened_under_a_spec_in_a_milestone_takes_the_spec_s_native_milestone()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(TASK, &on(147, None)),
        off_board(1),
        rest(MILESTONES, &held()),
        patch(TASK, &on(147, Some("1. Tables"))),
        rest(TASK, &on(147, Some("1. Tables"))),
        off_board(1),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let task = tracked.work(147, "task", None, Some(146))?;
    let issues = [tracked.work(146, "spec", Some("1. Tables"), None)?, task];
    tracked
        .follow(
            &issues,
            &issues[1],
            true,
            Vec::from([tracked.parented(146)?]),
        )
        .await??;
    assert_eq!(writes(&served.await??)?, [json!({"milestone": 1})]);
    Ok(())
}

#[tokio::test]
async fn giving_a_task_a_parent_sets_its_native_milestone_to_the_spec_s()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(TASK, &on(147, Some("1. Tables"))),
        off_board(1),
        rest(MILESTONES, &held()),
        patch(TASK, &on(147, Some("3. Owned playable slice"))),
        rest(TASK, &on(147, Some("3. Owned playable slice"))),
        off_board(1),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let task = tracked.work(147, "task", None, Some(146))?;
    let issues = [
        tracked.work(146, "spec", Some("3. Owned playable slice"), None)?,
        task,
    ];
    tracked
        .follow(
            &issues,
            &issues[1],
            false,
            Vec::from([tracked.parented(146)?]),
        )
        .await??;
    assert_eq!(writes(&served.await??)?, [json!({"milestone": 3})]);
    Ok(())
}

#[tokio::test]
async fn a_rerun_after_one_task_s_milestone_write_failed_sends_only_that_task_s_write()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(SPEC, &on(146, None)),
        off_board(1),
        rest(MILESTONES, &held()),
        patch(SPEC, &on(146, Some("1. Tables"))),
        rest(SPEC, &on(146, Some("1. Tables"))),
        off_board(1),
        rest(TASK, &on(147, None)),
        off_board(1),
        rest(MILESTONES, &held()),
        Exchange {
            status: 403,
            ..patch(TASK, &json!({"message": "Forbidden"}))
        },
        rest(OTHER, &on(148, None)),
        off_board(1),
        rest(MILESTONES, &held()),
        patch(OTHER, &on(148, Some("1. Tables"))),
        rest(OTHER, &on(148, Some("1. Tables"))),
        off_board(1),
        rest(SPEC, &on(146, Some("1. Tables"))),
        off_board(1),
        rest(TASK, &on(147, None)),
        off_board(1),
        rest(MILESTONES, &held()),
        patch(TASK, &on(147, Some("1. Tables"))),
        rest(TASK, &on(147, Some("1. Tables"))),
        off_board(1),
        rest(OTHER, &on(148, Some("1. Tables"))),
        off_board(1),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let issues = [
        tracked.work(146, "spec", Some("1. Tables"), None)?,
        tracked.work(147, "task", None, Some(146))?,
        tracked.work(148, "task", None, Some(146))?,
    ];
    let set = Vec::from([milestoned("1. Tables")]);
    tracked.set_as(1, &native(None), "1. Tables").await?;
    let failed = tracked
        .follow(&issues, &issues[0], false, set.clone())
        .await?;
    assert!(
        matches!(failed, Err(WriteError::EditRejected { .. })),
        "{failed:?}"
    );
    tracked
        .set_as(2, &native(Some("1. Tables")), "1. Tables")
        .await?;
    tracked.follow(&issues, &issues[0], false, set).await??;
    assert_eq!(writes(&served.await??)?, vec![json!({"milestone": 1}); 4]);
    Ok(())
}

#[tokio::test]
async fn a_sub_issue_in_another_repository_keeps_its_native_milestone()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(TASK, &on(147, None)),
        off_board(1),
        rest(MILESTONES, &held()),
        patch(TASK, &on(147, Some("1. Tables"))),
        rest(TASK, &on(147, Some("1. Tables"))),
        off_board(1),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let mut elsewhere = tracked.work(148, "task", None, Some(146))?;
    elsewhere.project = ProjectId::new(99);
    let issues = [
        tracked.work(146, "spec", Some("1. Tables"), None)?,
        tracked.work(147, "task", None, Some(146))?,
        elsewhere,
    ];
    tracked
        .follow(
            &issues,
            &issues[0],
            false,
            Vec::from([milestoned("1. Tables")]),
        )
        .await??;
    assert_eq!(writes(&served.await??)?, [json!({"milestone": 1})]);
    Ok(())
}

#[tokio::test]
async fn milestone_close_closes_the_native_milestone() -> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(MILESTONES, &held()),
        patch("/repos/owner/work/milestones/3", &milestone(3, "closed")),
    ])
    .await?;
    let mut tracked = Tracked::new(&base)?;
    let project = tracked.project;
    let records: Vec<Record> = tracked
        .milestones
        .milestones(project)
        .await
        .map_err(anyhow::Error::msg)?;
    let closing = home::milestone::closed(
        home::milestone::named("work", &records, "3. Owned playable slice")
            .map_err(anyhow::Error::msg)?,
    )
    .map_err(anyhow::Error::msg)?;
    tracked
        .milestones
        .save(project, &closing)
        .await
        .map_err(anyhow::Error::msg)?;
    assert_eq!(closing.milestone.state, State::Closed);
    assert_eq!(
        writes(&served.await??)?,
        [json!({
            "title": "3. Owned playable slice", "state": "closed",
            "description": "", "due_on": "2026-12-01T00:00:00Z"
        })]
    );
    Ok(())
}

#[tokio::test]
async fn milestone_new_opens_a_native_milestone() -> anyhow::Result<()> {
    let (base, served) = exchanges(vec![Exchange {
        method: "POST",
        status: 201,
        ..rest("/repos/owner/work/milestones", &milestone(4, "4. Beta"))
    }])
    .await?;
    let mut tracked = Tracked::new(&base)?;
    let project = tracked.project;
    let opened = home::milestone::opened(
        "work",
        &[],
        "4. Beta",
        home::milestone::Due::parse("2027-01-15"),
        "Ship it\n",
    )
    .map_err(anyhow::Error::msg)?;
    let wrote = tracked
        .milestones
        .open(project, Slug::new(1), &opened)
        .await
        .map_err(anyhow::Error::msg)?;
    assert_eq!(wrote.home_file, None);
    assert_eq!(
        writes(&served.await??)?,
        [json!({
            "title": "4. Beta", "state": "open",
            "description": "Ship it", "due_on": "2027-01-15T00:00:00Z"
        })]
    );
    Ok(())
}
