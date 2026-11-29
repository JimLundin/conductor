use serde_json::{Value, json};

use super::board::{Home, ISSUES, graphql, rest, sent};
use super::fields::issue_types;
use super::{Exchange, exchanges};
use crate::migration::migrate;

const ALL: &str = "/repos/owner/work/issues?state=all&sort=created&direction=asc&per_page=100&page=1";
const LABELS: &str = "/repos/owner/work/labels?per_page=100&page=1";

fn written(
    method: &'static str,
    path: &'static str,
    status: u16,
    reply: &str,
) -> Exchange {
    Exchange {
        path,
        method,
        lost: false,
        auth: ISSUES,
        status,
        body: String::from(reply),
        headers: Vec::new(),
    }
}

fn field(id: &str, field: &str, names: &[&str]) -> Value {
    let options: Vec<Value> = names
        .iter()
        .map(|name| json!({"id":format!("{id}-{name}"),"name":name,"color":"GRAY","description":""}))
        .collect();
    json!({"id":id,"name":field,"options":options})
}

fn view() -> Exchange {
    graphql(&json!({"data":{"node":{
        "url":"https://github.com/users/owner/projects/3",
        "fields":{"nodes":[
            field("PVTSSF_status", "Status", &["open","ready","active","review","done","dropped"]),
            field("PVTSSF_stage", "Stage", &["shape","spec","build"]),
            field("PVTSSF_priority", "Priority", &["low","normal"])
        ]},
        "workflows":{"nodes":[]}
    }}}))
}

fn types() -> Exchange {
    issue_types(&["Task", "Bug", "Feature"])
}

fn listed(labels: &[&str], issue_type: Option<&str>) -> Exchange {
    let named: Vec<Value> =
        labels.iter().map(|name| json!({ "name": name })).collect();
    rest(
        ALL,
        &json!([
            {"number":146,"node_id":"I_146","labels":named,"type":issue_type.map(|name| json!({"name":name}))},
            {"number":147,"node_id":"PR_147","labels":[{"name":"work/kind/task"}],"pull_request":{"url":"x"}}
        ]),
    )
}

fn items(values: &[(&str, &str)]) -> Exchange {
    let held: Vec<Value> = values
        .iter()
        .map(|(field, name)| json!({"name":name,"field":{"name":field}}))
        .collect();
    let items = if held.is_empty() {
        json!([])
    } else {
        json!([{"id":"PVTI_146","project":{"id":"PVT_work"},"fieldValues":{"nodes":held}}])
    };
    graphql(&json!({"data":{"nodes":[{"projectItems":{"nodes":items}}]}}))
}

fn defined(names: &[&str]) -> Exchange {
    let labels: Vec<Value> =
        names.iter().map(|name| json!({ "name": name })).collect();
    rest(LABELS, &json!(labels))
}

const MOVED: [&str; 3] =
    ["work/status/ready", "work/kind/task", "work/stage/build"];

#[tokio::test]
async fn the_migration_moves_status_kind_and_stage_labels_onto_the_board_and_the_issue_type_then_deletes_the_labels()
-> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let (url, served) = exchanges(vec![
        view(),
        types(),
        listed(&[MOVED[0], MOVED[1], MOVED[2], "help wanted"], None),
        items(&[]),
        defined(&[MOVED[0], MOVED[1], MOVED[2], "work/stage/spec", "help wanted"]),
        graphql(&json!({"data":{"addProjectV2ItemById":{"item":{"id":"PVTI_146"}}}})),
        graphql(&json!({"data":{"updateProjectV2ItemFieldValue":{"projectV2Item":{"id":"PVTI_146"}}}})),
        graphql(&json!({"data":{"updateProjectV2ItemFieldValue":{"projectV2Item":{"id":"PVTI_146"}}}})),
        written("PATCH", "/repos/owner/work/issues/146", 200, "{}"),
        written("DELETE", "/repos/owner/work/issues/146/labels/work%2Fkind%2Ftask", 200, "[]"),
        written("DELETE", "/repos/owner/work/issues/146/labels/work%2Fstatus%2Fready", 200, "[]"),
        written("DELETE", "/repos/owner/work/issues/146/labels/work%2Fstage%2Fbuild", 200, "[]"),
        written("DELETE", "/repos/owner/work/labels/work%2Fstatus%2Fready", 204, ""),
        written("DELETE", "/repos/owner/work/labels/work%2Fkind%2Ftask", 204, ""),
        written("DELETE", "/repos/owner/work/labels/work%2Fstage%2Fbuild", 204, ""),
        written("DELETE", "/repos/owner/work/labels/work%2Fstage%2Fspec", 204, ""),
    ])
    .await?;
    let (said, code) = migrate(
        home.catalog.path(),
        "work",
        &home.credentials(),
        &url,
        false,
    )
    .await
    .map_err(anyhow::Error::msg)?;
    let bodies = sent(&served.await??)?;
    assert_eq!(code, 0, "{said}");
    assert_eq!(bodies[2]["variables"], json!({"ids":["I_146"]}));
    assert_eq!(
        bodies[3]["variables"],
        json!({"board":"PVT_work","content":"I_146"})
    );
    assert_eq!(
        bodies[4]["variables"],
        json!({"board":"PVT_work","item":"PVTI_146","field":"PVTSSF_status","option":"PVTSSF_status-ready"})
    );
    assert_eq!(
        bodies[5]["variables"],
        json!({"board":"PVT_work","item":"PVTI_146","field":"PVTSSF_stage","option":"PVTSSF_stage-build"})
    );
    assert_eq!(bodies[6], json!({"type":"Task"}));
    assert_eq!(
        said,
        "#146: set Status ready, Stage build, issue type Task; remove work/kind/task, work/status/ready, work/stage/build\ndelete label definitions: work/status/ready, work/kind/task, work/stage/build, work/stage/spec\nissues read: 1; to change: 1; keeping a label: 0\n"
    );
    Ok(())
}

#[tokio::test]
async fn a_second_run_against_migrated_issues_makes_no_write()
-> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let (url, served) = exchanges(vec![
        view(),
        types(),
        listed(&["help wanted"], Some("Task")),
        items(&[("Status", "ready"), ("Stage", "build")]),
        defined(&["help wanted"]),
    ])
    .await?;
    let (said, code) = migrate(
        home.catalog.path(),
        "work",
        &home.credentials(),
        &url,
        false,
    )
    .await
    .map_err(anyhow::Error::msg)?;
    served.await??;
    assert_eq!(code, 0, "{said}");
    assert_eq!(said, "issues read: 1; to change: 0; keeping a label: 0\n");
    Ok(())
}

#[tokio::test]
async fn a_dry_run_prints_the_plan_and_writes_nothing() -> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let (url, served) = exchanges(vec![
        view(),
        types(),
        listed(&[MOVED[0], MOVED[2]], None),
        items(&[("Stage", "spec")]),
        defined(&[MOVED[0], MOVED[2]]),
    ])
    .await?;
    let (said, _) =
        migrate(home.catalog.path(), "work", &home.credentials(), &url, true)
            .await
            .map_err(anyhow::Error::msg)?;
    served.await??;
    assert_eq!(
        said,
        "dry run: nothing is written; `home project migrate-labels work` carries out this plan\n#146: set Status ready; Stage already spec; remove work/status/ready, work/stage/build\ndelete label definitions: work/status/ready, work/stage/build\nissues read: 1; to change: 1; keeping a label: 0\n"
    );
    Ok(())
}

#[tokio::test]
async fn a_kind_with_no_issue_type_keeps_its_label_and_its_definition()
-> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let (url, served) = exchanges(vec![
        view(),
        types(),
        listed(&["work/kind/spec"], None),
        items(&[("Status", "open")]),
        defined(&["work/kind/spec"]),
    ])
    .await?;
    let (said, _) = migrate(
        home.catalog.path(),
        "work",
        &home.credentials(),
        &url,
        false,
    )
    .await
    .map_err(anyhow::Error::msg)?;
    served.await??;
    assert_eq!(
        said,
        "#146: keep work/kind/spec: no issue type is named spec; add it in the account's settings under Issue types\nissues read: 1; to change: 0; keeping a label: 1\n"
    );
    Ok(())
}
