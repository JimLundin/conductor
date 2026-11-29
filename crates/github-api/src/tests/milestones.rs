use home::backend::Backends;
use home::flow::command::Mutation;
use home::issue::{Datum, Lookup, NativeIssue};
use home::milestone::{Listing, Record, State};
use home::operations::Handle;
use home::{ProjectId, Slug};
use home_store::MilestoneStore;
use project_runtime::operations::Operations;
use project_runtime::{IssueEdit, Registry, WriteError};
use serde_json::{Value, json};

use super::board::{Home, rest, sent};
use super::tracking::issue;
use super::{Exchange, exchanges};

const MILESTONES: &str =
    "/repos/owner/work/milestones?state=all&per_page=100&page=1";
const SPEC: &str = "/repos/owner/work/issues/146";
const CHILDREN: &str =
    "/repos/owner/work/issues/146/sub_issues?per_page=100&page=1";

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
        let home = Home::new("", "")?;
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
        self.registry
            .project(&self.backends)
            .edit_issue(
                &self.operations,
                Handle {
                    owner: [7; 32],
                    id: home::issue::EditId(1),
                },
                IssueEdit {
                    issue: Lookup {
                        project: self.project,
                        id: github::ISSUER
                            .read("146")
                            .ok_or(WriteError::Invalid)?,
                    },
                    seen: seen.revision(),
                    mutations: Vec::from([Mutation::Set {
                        field: String::from("milestone"),
                        value: Datum::Text(String::from(title)),
                    }]),
                },
            )
            .await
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

fn patch(path: &'static str, reply: &Value) -> Exchange {
    Exchange {
        method: "PATCH",
        ..rest(path, reply)
    }
}

fn children() -> Exchange {
    rest(CHILDREN, &json!([on(147, None), on(148, None)]))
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
async fn setting_a_spec_s_milestone_sets_the_native_milestone_on_each_child_and_the_spec()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(SPEC, &on(146, None)),
        rest(MILESTONES, &held()),
        children(),
        patch("/repos/owner/work/issues/147", &on(147, Some("1. Tables"))),
        patch("/repos/owner/work/issues/148", &on(148, Some("1. Tables"))),
        patch(SPEC, &on(146, Some("1. Tables"))),
        rest(SPEC, &on(146, Some("1. Tables"))),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let written = tracked.set(&native(None), "1. Tables").await?;
    assert_eq!(written.milestone.as_deref(), Some("1. Tables"));
    assert_eq!(sent(&served.await??)?, vec![json!({"milestone": 1}); 3]);
    Ok(())
}

#[tokio::test]
async fn moving_a_spec_to_another_milestone_moves_its_children_with_it()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(SPEC, &on(146, Some("1. Tables"))),
        rest(MILESTONES, &held()),
        children(),
        patch("/repos/owner/work/issues/147", &on(147, Some("3. Owned"))),
        patch("/repos/owner/work/issues/148", &on(148, Some("3. Owned"))),
        patch(SPEC, &on(146, Some("3. Owned playable slice"))),
        rest(SPEC, &on(146, Some("3. Owned playable slice"))),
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
    assert_eq!(sent(&served.await??)?, vec![json!({"milestone": 3}); 3]);
    Ok(())
}

#[tokio::test]
async fn clearing_a_spec_s_milestone_clears_it_on_the_spec_and_its_children()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        rest(SPEC, &on(146, Some("1. Tables"))),
        children(),
        patch("/repos/owner/work/issues/147", &on(147, None)),
        patch("/repos/owner/work/issues/148", &on(148, None)),
        patch(SPEC, &on(146, None)),
        rest(SPEC, &on(146, None)),
    ])
    .await?;
    let tracked = Tracked::new(&base)?;
    let written = tracked.set(&native(Some("1. Tables")), "").await?;
    assert_eq!(written.milestone, None);
    assert_eq!(sent(&served.await??)?, vec![json!({"milestone": null}); 3]);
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
        sent(&served.await??)?,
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
        sent(&served.await??)?,
        [json!({
            "title": "4. Beta", "state": "open",
            "description": "Ship it", "due_on": "2027-01-15T00:00:00Z"
        })]
    );
    Ok(())
}
