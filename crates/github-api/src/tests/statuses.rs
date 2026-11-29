use std::collections::BTreeMap;

use github::access::Repository;
use home::backend::Capability;
use home::flow::command::Mutation;
use home::issue::{Entry, IssueState, LogEvent, NativeIssue, Part};
use home::operations::Handle;
use project_runtime::IssueTracker as _;
use serde_json::{Value, json};

use super::comments::{CREATED, Writer, comment, posted, sent as created};
use super::edits::Editor;
use super::tracking::{issue, lookup, reply, tracker};
use super::{Exchange, exchanges};
use crate::{Client, Tracker, credential::Source};

const ISSUE: &str = "/repos/owner/work/issues/146";
const COMMENTS: &str =
    "/repos/owner/work/issues/146/comments?per_page=100&page=1";
const BOARD: &str = "PVT_work";

fn on_board(base: &str) -> anyhow::Result<Tracker> {
    let boards = Client::new(
        Repository::parse("owner/work")?,
        &Source::Classic {
            token: "boards-fixture".into(),
        },
        base,
    )?;
    Ok(tracker(base)?.on_board(boards, String::from(BOARD)))
}

fn graphql(reply: &Value) -> Exchange {
    Exchange {
        path: "/graphql",
        method: "POST",
        lost: false,
        auth: "Bearer boards-fixture",
        status: 200,
        body: reply.to_string(),
        headers: Vec::new(),
    }
}

fn held(status: Option<&str>) -> Exchange {
    let items = status.map_or_else(Vec::new, |name| {
        Vec::from([json!({
            "project": {"id": BOARD},
            "fieldValues": {"nodes": [
                {},
                {"name": name, "updatedAt": "2026-11-03T08:00:00Z", "field": {"name": "Status"}}
            ]}
        })])
    });
    graphql(&json!({"data": {"nodes": [{"projectItems": {"nodes": items}}]}}))
}

fn found(item: Option<&str>) -> Exchange {
    let items = item.map_or_else(Vec::new, |id| {
        Vec::from([json!({"id": id, "project": {"id": BOARD}})])
    });
    graphql(&json!({"data": {
        "repository": {"issue": {"id": "I_test", "projectItems": {"nodes": items}}},
        "node": {"field": {"id": "PVTSSF_status", "options": [
            {"id": "o1", "name": "open", "color": "GRAY", "description": ""},
            {"id": "o3", "name": "active", "color": "YELLOW", "description": ""},
            {"id": "o5", "name": "done", "color": "GREEN", "description": ""},
            {"id": "o6", "name": "dropped", "color": "GRAY", "description": ""}
        ]}}
    }}))
}

fn set() -> Exchange {
    graphql(
        &json!({"data": {"updateProjectV2ItemFieldValue": {"projectV2Item": {"id": "PVTI_146"}}}}),
    )
}

fn state(reason: Option<&str>) -> Value {
    let mut value = issue(146, 9146);
    if let Some(closed) = reason {
        value["state"] = json!("closed");
        value["state_reason"] = json!(closed);
    }
    value
}

fn patched(reason: &str) -> Exchange {
    Exchange {
        method: "PATCH",
        ..reply(ISSUE, 200, &state(Some(reason)))
    }
}

fn seen(status: Option<&str>) -> NativeIssue {
    NativeIssue {
        title: String::from("Native issue"),
        issue_type: None,
        body: String::from("Visible human text"),
        labels: Vec::new(),
        open: true,
        reason: None,
        board: status.map_or_else(BTreeMap::new, |name| {
            BTreeMap::from([(String::from("Status"), String::from(name))])
        }),
        milestone: None,
    }
}

fn move_to(status: &str) -> Vec<Mutation> {
    Vec::from([Mutation::Move {
        part: Part::Status,
        to: String::from(status),
    }])
}

fn sent(received: &[hyper::body::Bytes]) -> Vec<Value> {
    received
        .iter()
        .filter(|body| !body.is_empty())
        .filter_map(|body| serde_json::from_slice(body).ok())
        .collect()
}

fn variables(bodies: &[Value]) -> Vec<Value> {
    bodies
        .iter()
        .filter(|body| {
            body["query"]
                .as_str()
                .is_some_and(|query| query.starts_with("mutation"))
        })
        .map(|body| body["variables"].clone())
        .collect()
}

#[tokio::test]
async fn a_move_to_the_terminal_status_closes_the_issue_as_completed_and_sets_its_status_on_the_board()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        reply(ISSUE, 200, &state(None)),
        held(Some("active")),
        patched("completed"),
        reply(ISSUE, 200, &state(Some("completed"))),
        held(Some("active")),
        found(Some("PVTI_146")),
        set(),
        reply(ISSUE, 200, &state(Some("completed"))),
        held(Some("Done")),
    ])
    .await?;
    let editor = Editor::with(on_board(&base)?)?;
    let handle = editor.operations.handle()?;
    let written = editor
        .edit(handle, &seen(Some("active")), move_to("done"))
        .await?;
    assert_eq!(
        written.board.get("Status").map(String::as_str),
        Some("done")
    );
    let bodies = sent(&served.await??);
    assert!(
        bodies
            .contains(&json!({"state": "closed", "state_reason": "completed"}))
    );
    assert_eq!(
        variables(&bodies),
        [
            json!({"board": BOARD, "item": "PVTI_146", "field": "PVTSSF_status", "option": "o5"})
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_move_to_the_dropped_status_closes_the_issue_as_not_planned_and_adds_it_to_the_board()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        reply(ISSUE, 200, &state(None)),
        held(None),
        patched("not_planned"),
        reply(ISSUE, 200, &state(Some("not_planned"))),
        held(None),
        found(None),
        graphql(&json!({"data": {"addProjectV2ItemById": {"item": {"id": "PVTI_new"}}}})),
        set(),
        reply(ISSUE, 200, &state(Some("not_planned"))),
        held(Some("dropped")),
    ])
    .await?;
    let editor = Editor::with(on_board(&base)?)?;
    let handle = editor.operations.handle()?;
    editor.edit(handle, &seen(None), move_to("dropped")).await?;
    let bodies = sent(&served.await??);
    assert!(
        bodies.contains(
            &json!({"state": "closed", "state_reason": "not_planned"})
        )
    );
    assert_eq!(
        variables(&bodies),
        [
            json!({"board": BOARD, "content": "I_test"}),
            json!({"board": BOARD, "item": "PVTI_new", "field": "PVTSSF_status", "option": "o6"}),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn an_issue_githubs_workflow_moved_to_done_on_close_reads_as_done_with_the_move_logged_as_made_by_github()
-> anyhow::Result<()> {
    let logged = "<!-- conductor-log\nop\n-->\n2026-11-02T09:00:00Z laptop·cli status active→review: built\n";
    let (base, served) = exchanges(vec![
        reply(ISSUE, 200, &state(Some("completed"))),
        held(Some("Done")),
        reply(
            COMMENTS,
            200,
            &json!([comment(2, logged, "2026-11-02T09:00:00Z")]),
        ),
    ])
    .await?;
    let observed = on_board(&base)?.read(lookup("146")?).await?;
    served.await??;
    let IssueState::Valid { issue, .. } = observed.state else {
        return Err(anyhow::anyhow!("unreadable: {:?}", observed.findings));
    };
    assert_eq!(issue.status, "done");
    assert_eq!(issue.log.last(), Some(&moved_by_github()));
    Ok(())
}

fn moved_by_github() -> Entry {
    Entry {
        at: Some(String::from("2026-11-03T08:00:00Z")),
        by: Some(String::from("github")),
        event: LogEvent::Status {
            from: String::from("review"),
            to: String::from("done"),
        },
        text: String::from("GitHub set the board's Status"),
    }
}

fn handle(id: u128) -> Handle {
    Handle {
        owner: [7; 32],
        id: home::issue::EditId(id),
    }
}

#[tokio::test]
async fn the_next_note_after_github_moved_an_issue_to_done_first_posts_the_move_signed_github_and_a_later_read_shows_it_once()
-> anyhow::Result<()> {
    let built = comment(
        2,
        "<!-- conductor-log\nop\n-->\n2026-11-02T09:00:00Z laptop·cli status active→review: built\n",
        "2026-11-02T09:00:00Z",
    );
    let (first, second) = (handle(41), handle(42));
    let note = Entry {
        at: Some(String::from("2026-11-04T08:00:00Z")),
        by: Some(String::from("laptop·cli")),
        event: LogEvent::Note,
        text: String::from("followed up"),
    };
    let marking = on_board("http://127.0.0.1:9")?;
    let moved_body = marking.logged(&moved_by_github(), first);
    let note_body = marking.logged(&note, second);
    let moved = comment(3, &moved_body, "2026-11-04T08:00:00Z");
    let noted = comment(4, &note_body, "2026-11-04T08:00:01Z");
    let before = json!([built.clone()]);
    let between = json!([built.clone(), moved.clone()]);
    let after = json!([built, moved.clone(), noted.clone()]);
    let (base, served) = exchanges(vec![
        reply(ISSUE, 200, &state(Some("completed"))),
        held(Some("Done")),
        reply(COMMENTS, 200, &before),
        reply(COMMENTS, 200, &before),
        reply(COMMENTS, 200, &before),
        created("POST", CREATED, &moved),
        reply(COMMENTS, 200, &between),
        reply(COMMENTS, 200, &between),
        reply(COMMENTS, 200, &between),
        created("POST", CREATED, &noted),
        reply(COMMENTS, 200, &after),
        reply(ISSUE, 200, &state(Some("completed"))),
        held(Some("Done")),
        reply(COMMENTS, 200, &after),
    ])
    .await?;
    let writer = Writer::with(
        on_board(&base)?,
        Vec::from([Capability::ReadIssues, Capability::WriteIssues]),
    )?;
    let project = writer.registry.project(&writer.backends);
    let issue = lookup("146")?;
    project
        .log_unlogged_move(&writer.operations, first, issue.clone())
        .await?;
    project
        .append_note(&writer.operations, second, issue.clone(), &note)
        .await?;
    let observed = on_board(&base)?.read(issue).await?;
    assert_eq!(posted(&served.await??), [moved_body, note_body]);
    let IssueState::Valid { issue, .. } = observed.state else {
        return Err(anyhow::anyhow!("unreadable: {:?}", observed.findings));
    };
    let github = issue
        .log
        .iter()
        .filter(|entry| entry.by.as_deref() == Some("github"))
        .collect::<Vec<_>>();
    assert_eq!(github, [&moved_by_github()]);
    assert_eq!(issue.log.last(), Some(&note));
    Ok(())
}

#[tokio::test]
async fn an_issue_closed_as_not_planned_whose_board_status_reads_done_reads_as_the_first_dropped_status()
-> anyhow::Result<()> {
    let (base, served) = exchanges(vec![
        reply(ISSUE, 200, &state(Some("not_planned"))),
        held(Some("Done")),
        reply(COMMENTS, 200, &json!([])),
    ])
    .await?;
    let observed = on_board(&base)?.read(lookup("146")?).await?;
    served.await??;
    let IssueState::Valid { issue, .. } = observed.state else {
        return Err(anyhow::anyhow!("unreadable: {:?}", observed.findings));
    };
    assert_eq!(issue.status, "dropped");
    Ok(())
}
