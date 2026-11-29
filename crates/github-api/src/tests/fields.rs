use std::collections::BTreeMap;

use home::backend::Backends;
use home::flow::command::{Change, Mutation};
use home::issue::body::Body;
use home::issue::{
    Datum, Entry, Issue, IssueState, LogEvent, Lookup, NativeIssue,
    Observation, Part,
};
use home::operations::Handle;
use home::{ProjectId, UnixMillis};
use project_runtime::operations::Operations;
use project_runtime::{IssueEdit, IssueTracker, Registry};
use serde_json::{Value, json};
use std::sync::Arc;

use super::board::{Home, ISSUES, graphql, rest, sent};
use super::tracking::issue;
use super::{Exchange, exchanges};
use crate::inspect::inspect_project;

const LIST: &str = "/repos/owner/work/issues?state=all&sort=created&direction=asc&per_page=100&page=1";
const OPEN: &str = "/repos/owner/work/issues";
const MADE: &str = "/repos/owner/work/issues/147";
const ISSUE: &str = "/repos/owner/work/issues/146";
const COMMENTS: &str =
    "/repos/owner/work/issues/146/comments?per_page=100&page=1";

struct Writer {
    _home: Home,
    tracker: Arc<dyn IssueTracker>,
    operations: Operations,
    registry: Registry,
    backends: Backends,
    project: ProjectId,
}

impl Writer {
    fn new(base: &str) -> anyhow::Result<Self> {
        let home = Home::new("board = \"PVT_work\"\n", "")?;
        let snapshot = home_files::configuration(
            home.catalog.path(),
            home::tracker::Issuers::new(&[github::ISSUER]),
        );
        let project = snapshot
            .project("work")
            .ok_or_else(|| anyhow::anyhow!("no project"))?;
        let reader = crate::canvases::connect_with(
            home.data.path(),
            &snapshot,
            project,
            home.credentials(),
            base,
        )
        .map_err(anyhow::Error::msg)?
        .connector
        .connect()?;
        let mut registry = Registry::default();
        registry
            .register_tracker(reader.registration, Arc::clone(&reader.tracker))
            .map_err(|refusal| anyhow::anyhow!("{refusal:?}"))?;
        let operations = Operations::adopt(home.data.path(), || Ok([7; 32]))?;
        Ok(Self {
            operations,
            registry,
            backends: project.backends.clone(),
            project: project.id,
            tracker: reader.tracker,
            _home: home,
        })
    }

    fn lookup(&self, number: &str) -> anyhow::Result<Lookup> {
        Ok(Lookup {
            project: self.project,
            id: github::ISSUER
                .read(number)
                .ok_or_else(|| anyhow::anyhow!("no id"))?,
        })
    }
}

fn handle(id: u128) -> Handle {
    Handle {
        owner: [7; 32],
        id: home::issue::EditId(id),
    }
}

fn post(path: &'static str, auth: &'static str, reply: &Value) -> Exchange {
    Exchange {
        method: "POST",
        auth,
        status: 201,
        ..rest(path, reply)
    }
}

pub(super) fn issue_types(names: &[&str]) -> Exchange {
    let nodes: Vec<Value> =
        names.iter().map(|name| json!({ "name": name })).collect();
    Exchange {
        auth: ISSUES,
        ..graphql(
            &json!({"data":{"repository":{"issueTypes":{"nodes":nodes}}}}),
        )
    }
}

fn values(node: &str, set: &[(&str, &str)]) -> Exchange {
    let mut found: Vec<Value> = set
        .iter()
        .map(|(field, name)| json!({"name":name,"field":{"name":field}}))
        .collect();
    found.push(json!({}));
    graphql(
        &json!({"data":{"nodes":[{"id":node,"projectItems":{"nodes":[
            {"project":{"id":"PVT_other"},"fieldValues":{"nodes":[{"name":"elsewhere","field":{"name":"Stage"}}]}},
            {"project":{"id":"PVT_work"},"fieldValues":{"nodes":found}}
        ]}}]}}),
    )
}

fn not_on_board(node: &str) -> Exchange {
    graphql(
        &json!({"data":{"nodes":[{"id":node,"projectItems":{"nodes":[]}}]}}),
    )
}

fn found(
    node: &str,
    item: Option<&str>,
    field: &str,
    held: &[(&str, &str)],
) -> Exchange {
    let options: Vec<Value> = held
        .iter()
        .map(|(id, name)| json!({"id":id,"name":name,"color":"GRAY","description":""}))
        .collect();
    let items: Vec<Value> = item
        .into_iter()
        .map(|id| json!({"id":id,"project":{"id":"PVT_work"}}))
        .collect();
    graphql(&json!({"data":{
        "repository":{"issue":{"id":node,"projectItems":{"nodes":items}}},
        "node":{"field":{"id":field,"options":options}}
    }}))
}

fn add() -> Exchange {
    graphql(
        &json!({"data":{"addProjectV2ItemById":{"item":{"id":"PVTI_item"}}}}),
    )
}

fn set() -> Exchange {
    graphql(
        &json!({"data":{"updateProjectV2ItemFieldValue":{"projectV2Item":{"id":"PVTI_item"}}}}),
    )
}

fn stages() -> [(&'static str, &'static str); 3] {
    [("s1", "shape"), ("s2", "spec"), ("s3", "build")]
}

fn priorities() -> [(&'static str, &'static str); 2] {
    [("p1", "low"), ("p2", "normal")]
}

fn typed(mut value: Value, name: &str) -> Value {
    value["type"] =
        json!({"id":1,"node_id":"IT_1","name":name,"description":null});
    value
}

fn opened() -> Entry {
    Entry {
        at: Some(String::from("2026-11-29T10:00:00Z")),
        by: Some(String::from("devbox·claude")),
        event: LogEvent::Note,
        text: String::from("opened."),
    }
}

fn change(project: ProjectId) -> anyhow::Result<Change> {
    let issue = Issue {
        id: home::tracker::Issuer::MARKDOWN
            .read("0v2abcde")
            .ok_or_else(|| anyhow::anyhow!("id"))?,
        project,
        created: Some(UnixMillis(1000)),
        title: String::from("Opened on a board"),
        kind: String::from("task"),
        status: String::from("open"),
        stage: Some(String::from("build")),
        fields: BTreeMap::from([(
            String::from("priority"),
            Datum::Text(String::from("normal")),
        )]),
        links: BTreeMap::new(),
        body: String::new(),
        sections: Vec::new(),
        checklist: Vec::new(),
        log: Vec::new(),
        notes: Vec::new(),
        branch: String::new(),
        canvases: Vec::new(),
    };
    Ok(Change {
        observation: Observation::mapped(
            issue,
            Body::new(&[String::from("What")], &opened()),
        ),
        created: true,
        mutations: Vec::from([Mutation::Note(opened())]),
    })
}

fn made(create: &Value) -> Value {
    let mut made = typed(issue(147, 9147), "Task");
    made["node_id"] = json!("I_made");
    made["title"] = create["title"].clone();
    made["body"] = create["body"].clone();
    made
}

#[tokio::test]
async fn a_new_issue_on_a_board_gets_its_kind_as_the_issue_type_and_its_stage_and_priority_as_board_fields_and_no_work_label()
-> anyhow::Result<()> {
    let probe = Writer::new("http://127.0.0.1:9")?;
    let fresh = handle(31);
    let planned = probe
        .tracker
        .opening(&change(probe.project)?, fresh)
        .map_err(anyhow::Error::msg)?;
    let create = serde_json::to_value(&planned)?;
    let made = made(&create);
    let (base, served) = exchanges(vec![
        rest(LIST, &json!([])),
        issue_types(&["Task", "Bug", "Feature"]),
        post(OPEN, ISSUES, &made),
        rest(MADE, &made),
        not_on_board("I_made"),
        rest(MADE, &made),
        not_on_board("I_made"),
        found("I_made", None, "PVTSSF_priority", &priorities()),
        add(),
        set(),
        rest(MADE, &made),
        values("I_made", &[("Priority", "normal")]),
        found("I_made", Some("PVTI_item"), "PVTSSF_stage", &stages()),
        set(),
        rest(MADE, &made),
        values("I_made", &[("Stage", "build"), ("Priority", "normal")]),
    ])
    .await?;
    let writer = Writer::new(&base)?;
    let id = writer
        .registry
        .project(&writer.backends)
        .open_issue(&writer.operations, fresh, &change(writer.project)?)
        .await?;
    assert_eq!(id.to_string(), "147");
    let bodies = sent(&served.await??)?;
    assert_eq!(
        bodies[0]["variables"],
        json!({"owner":"owner","name":"work"})
    );
    assert_eq!(bodies[1]["type"], "Task");
    assert_eq!(bodies[1]["labels"], json!([]));
    assert_eq!(bodies[4]["variables"]["field"], "Priority");
    assert_eq!(
        bodies[5]["variables"],
        json!({"board":"PVT_work","content":"I_made"})
    );
    assert_eq!(
        bodies[6]["variables"],
        json!({"board":"PVT_work","item":"PVTI_item","field":"PVTSSF_priority","option":"p2"})
    );
    assert_eq!(bodies[8]["variables"]["field"], "Stage");
    assert_eq!(
        bodies[9]["variables"],
        json!({"board":"PVT_work","item":"PVTI_item","field":"PVTSSF_stage","option":"s3"})
    );
    assert_eq!(bodies.len(), 11);
    Ok(())
}

#[tokio::test]
async fn a_move_to_a_stage_on_a_board_sets_the_boards_stage_field_and_adds_no_label()
-> anyhow::Result<()> {
    let observed = typed(issue(146, 9146), "Task");
    let (base, served) = exchanges(vec![
        rest(ISSUE, &observed),
        values("I_test", &[("Stage", "spec")]),
        found("I_test", Some("PVTI_item"), "PVTSSF_stage", &stages()),
        set(),
        rest(ISSUE, &observed),
        values("I_test", &[("Stage", "build")]),
    ])
    .await?;
    let writer = Writer::new(&base)?;
    let seen = NativeIssue {
        title: String::from("Native issue"),
        issue_type: Some(String::from("Task")),
        body: String::from("Visible human text"),
        labels: Vec::new(),
        open: true,
        reason: None,
        board: BTreeMap::from([(String::from("Stage"), String::from("spec"))]),
        milestone: None,
    };
    let edited = writer
        .registry
        .project(&writer.backends)
        .edit_issue(
            &writer.operations,
            handle(32),
            IssueEdit {
                issue: writer.lookup("146")?,
                seen: seen.revision(),
                mutations: Vec::from([Mutation::Move {
                    part: Part::Stage,
                    to: String::from("build"),
                }]),
            },
        )
        .await?;
    assert_eq!(edited.board.get("Stage").map(String::as_str), Some("build"));
    assert_eq!(edited.labels, Vec::<String>::new());
    let bodies = sent(&served.await??)?;
    assert_eq!(
        bodies,
        [
            json!({"query":bodies[0]["query"],"variables":{"ids":["I_test"]}}),
            json!({"query":bodies[1]["query"],"variables":{"owner":"owner","name":"work","number":146,"board":"PVT_work","field":"Stage"}}),
            json!({"query":bodies[2]["query"],"variables":{"board":"PVT_work","item":"PVTI_item","field":"PVTSSF_stage","option":"s3"}}),
            json!({"query":bodies[3]["query"],"variables":{"ids":["I_test"]}}),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn an_issue_on_a_board_reads_its_kind_from_its_issue_type_and_its_stage_and_priority_from_the_board()
-> anyhow::Result<()> {
    let mut observed = typed(issue(146, 9146), "Bug");
    observed["labels"] = json!([{
        "id": 1, "node_id": "LA_1", "url": "{api}/labels/1",
        "name": "work/stage/shape", "color": "ededed", "default": false, "description": null
    }]);
    let (base, served) = exchanges(vec![
        rest(ISSUE, &observed),
        values("I_test", &[("Stage", "build"), ("Priority", "high")]),
        rest(COMMENTS, &json!([])),
    ])
    .await?;
    let writer = Writer::new(&base)?;
    let read = writer
        .registry
        .project(&writer.backends)
        .read_issue(writer.lookup("146")?)
        .await?;
    served.await??;
    let IssueState::Valid { issue, .. } = read.state else {
        return Err(anyhow::anyhow!("{:?}", read.findings));
    };
    assert_eq!(issue.kind, "bug");
    assert_eq!(issue.stage.as_deref(), Some("build"));
    assert_eq!(
        issue.fields.get("priority"),
        Some(&Datum::Text(String::from("high")))
    );
    Ok(())
}

#[tokio::test]
async fn a_kind_with_no_issue_type_of_its_name_makes_access_name_it()
-> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let mut repository = super::board::repository();
    repository["node_id"] = json!("R_work");
    let (url, served) = exchanges(vec![
        rest("/repos/owner/work", &repository),
        rest("/repos/owner/work/issues?per_page=1", &json!([])),
        graphql(&json!({"data":{"node":{
            "url":"https://github.com/users/owner/projects/3",
            "fields":{"nodes":[{}]},
            "workflows":{"nodes":[
                {"name":"Auto-add to project","enabled":true},
                {"name":"Item reopened","enabled":true}
            ]}
        }}})),
        issue_types(&["Task", "bug", "Feature"]),
    ])
    .await?;
    let (report, code) =
        inspect_project(home.catalog.path(), "work", &home.credentials(), &url)
            .await
            .map_err(anyhow::Error::msg)?;
    served.await??;
    assert_eq!(
        report,
        "issues: accessible\nboard: accessible at https://github.com/users/owner/projects/3\nissue types: no type is named after the kinds spec, decision, review; add them in the account's settings under Issue types\n"
    );
    assert_eq!(code, 0);
    Ok(())
}

#[tokio::test]
async fn board_setup_brings_an_existing_stage_field_in_line_with_the_flows_stages_keeping_its_option_ids()
-> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let option = |id: &str, name: &str, color: &str, description: &str| json!({"id":id,"name":name,"color":color,"description":description});
    let status = json!([
        option("o1", "open", "GRAY", "idle"),
        option("o2", "ready", "BLUE", "startable"),
        option("o3", "active", "YELLOW", "active"),
        option("o4", "review", "PURPLE", "review"),
        option("o5", "done", "GREEN", "terminal"),
        option("o6", "dropped", "GRAY", "dropped"),
    ]);
    let priority = json!([
        option("p1", "low", "GRAY", ""),
        option("p2", "normal", "GRAY", ""),
        option("p3", "high", "GRAY", ""),
        option("p4", "urgent", "RED", "now"),
    ]);
    let stage = json!([
        option("s2", "Shape", "BLUE", "Talk it through"),
        option("s9", "Polish", "GRAY", ""),
    ]);
    let (url, served) = exchanges(vec![
        graphql(&json!({"data":{"node":{
            "url":"https://github.com/users/owner/projects/3",
            "fields":{"nodes":[
                {"id":"PVTSSF_status","name":"Status","options":status},
                {"id":"PVTSSF_stage","name":"Stage","options":stage},
                {"id":"PVTSSF_priority","name":"Priority","options":priority}
            ]},
            "workflows":{"nodes":[]}
        }}})),
        graphql(&json!({"data":{"updateProjectV2Field":{"projectV2Field":{"id":"PVTSSF_stage"}}}})),
        rest("/repos/owner/work/issues?state=open&per_page=100&page=1", &json!([])),
    ])
    .await?;
    let (said, _) = crate::board::set_up(
        home.catalog.path(),
        "work",
        &home.credentials(),
        &url,
    )
    .await
    .map_err(anyhow::Error::msg)?;
    let bodies = sent(&served.await??)?;
    let gray =
        |name: &str| json!({"name":name,"color":"GRAY","description":""});
    assert_eq!(
        bodies[1]["variables"],
        json!({"field":"PVTSSF_stage","options":[
            gray("intake"),
            option("s2", "shape", "BLUE", "Talk it through"),
            gray("spec"), gray("slice"), gray("build"), gray("review"), gray("land"),
        ]})
    );
    assert_eq!(bodies.len(), 2);
    assert!(said.contains("removed Stage options: Polish"), "{said}");
    Ok(())
}
