use std::path::Path;

use serde_json::{Value, json};

use super::tracking::author;
use super::{Exchange, exchanges};
use crate::HostCredentials;
use crate::board::set_up;
use crate::inspect::inspect_project;

const PROJECT: &str = "7w85je";
pub(super) const FLOW: &str =
    include_str!("../../../home/src/flow/test-flow.toml");
pub(super) const ISSUES: &str = "Bearer issues-fixture";
pub(super) const BOARDS: &str = "Bearer boards-fixture";
const OPEN: &str = "/repos/owner/work/issues?state=open&per_page=100&page=1";
const CREDENTIALS: &str = r#"
["host/work"]
repository = "owner/work"
write_issues = true
["host/work".source]
kind = "fine_grained"
token = "issues-fixture"

["fleet/github-boards-owner"]
account = "owner"
["fleet/github-boards-owner".source]
kind = "classic"
token = "boards-fixture"
"#;

pub(super) struct Home {
    pub(super) catalog: tempfile::TempDir,
    pub(super) data: tempfile::TempDir,
}

impl Home {
    pub(super) fn new(tracker: &str, statuses: &str) -> anyhow::Result<Self> {
        Self::holding(&format!(
            "[projects.{PROJECT}.backends.tracker]\nadapter = \"github\"\nresource = \"owner/work\"\ncredential = \"host/work\"\n{tracker}{statuses}"
        ))
    }

    fn holding(tracker: &str) -> anyhow::Result<Self> {
        use std::os::unix::fs::PermissionsExt as _;
        let catalog = tempfile::tempdir()?;
        std::fs::write(
            catalog.path().join("home.toml"),
            format!(
                "{FLOW}\n[projects.{PROJECT}]\nname = \"work\"\ntitle = \"Work board\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n\n{tracker}"
            ),
        )?;
        let data = tempfile::tempdir()?;
        let path = data.path().join("project-credentials.toml");
        std::fs::write(&path, CREDENTIALS)?;
        std::fs::set_permissions(
            &path,
            std::fs::Permissions::from_mode(0o600),
        )?;
        Ok(Self { catalog, data })
    }

    pub(super) fn credentials(&self) -> HostCredentials {
        HostCredentials::with_fleet(self.data.path(), |_: &Path, _: &str| {
            Ok(project_runtime::transport::SharedCredential::Standalone)
        })
    }

    fn home_file(&self) -> anyhow::Result<String> {
        Ok(std::fs::read_to_string(
            self.catalog.path().join("home.toml"),
        )?)
    }

    fn recorded_board(&self) -> Result<Option<String>, String> {
        let configuration = home_files::configuration(
            self.catalog.path(),
            home::tracker::Issuers::new(&[github::ISSUER]),
        );
        let selected = github::configuration::selected(&configuration, "work")?;
        Ok(selected
            .tracker
            .and_then(|tracker| tracker.selection.board.clone()))
    }
}

pub(super) fn graphql(reply: &Value) -> Exchange {
    Exchange {
        path: "/graphql",
        method: "POST",
        lost: false,
        auth: BOARDS,
        status: 200,
        body: reply.to_string(),
        headers: Vec::new(),
    }
}

pub(super) fn rest(path: &'static str, reply: &Value) -> Exchange {
    Exchange {
        path,
        method: "GET",
        lost: false,
        auth: ISSUES,
        status: 200,
        body: reply.to_string(),
        headers: Vec::new(),
    }
}

pub(super) fn repository() -> Value {
    let mut owner = author();
    owner["login"] = json!("owner");
    owner["node_id"] = json!("U_owner");
    json!({"id":7,"node_id":"R_work","name":"work","full_name":"owner/work","url":"https://api.github.com/repos/owner/work","private":true,"default_branch":"main","owner":owner})
}

fn view(options: &Value, workflows: &Value) -> Value {
    json!({"data":{"node":{
        "url":"https://github.com/users/owner/projects/3",
        "fields":{"nodes":[{"id":"PVTSSF_status","name":"Status","options":options}]},
        "workflows":{"nodes":workflows}
    }}})
}

fn created_field() -> Value {
    json!({"data":{"createProjectV2Field":{"projectV2Field":{"id":"PVTSSF_new"}}}})
}

fn open_issues() -> Value {
    json!([{"node_id":"I_one"},{"node_id":"PR_two","pull_request":{"url":"x"}},{"node_id":"I_three"}])
}

fn added() -> Value {
    json!({"data":{"i0":{"item":{"id":"PVTI_1"}},"i1":{"item":{"id":"PVTI_3"}}}})
}

pub(super) fn sent(
    bodies: &[hyper::body::Bytes],
) -> anyhow::Result<Vec<Value>> {
    bodies
        .iter()
        .filter(|body| !body.is_empty())
        .map(|body| Ok(serde_json::from_slice(body)?))
        .collect()
}

fn option(
    id: Option<&str>,
    name: &str,
    color: &str,
    description: &str,
) -> Value {
    let mut option =
        json!({"name":name,"color":color,"description":description});
    if let Some(kept) = id {
        option["id"] = json!(kept);
    }
    option
}

fn fresh_board_exchanges() -> Vec<Exchange> {
    let fresh = json!([
        {"id":"f75ad846","name":"Todo","color":"GREEN","description":""},
        {"id":"47fc9ee4","name":"In Progress","color":"YELLOW","description":""},
        {"id":"98236657","name":"Done","color":"PURPLE","description":""}
    ]);
    vec![
        rest("/repos/owner/work", &repository()),
        graphql(
            &json!({"data":{"createProjectV2":{"projectV2":{"id":"PVT_new","url":"https://github.com/users/owner/projects/3"}}}}),
        ),
        graphql(&view(
            &fresh,
            &json!([{"name":"Item closed","enabled":true}]),
        )),
        graphql(
            &json!({"data":{"updateProjectV2Field":{"projectV2Field":{"id":"PVTSSF_status"}}}}),
        ),
        graphql(&created_field()),
        graphql(&created_field()),
        rest(OPEN, &open_issues()),
        graphql(&added()),
    ]
}

#[tokio::test]
async fn a_tracker_written_as_an_inline_table_gets_the_new_boards_id()
-> anyhow::Result<()> {
    let home = Home::holding(&format!(
        "[projects.{PROJECT}.backends]\ntracker = {{ adapter = \"github\", resource = \"owner/work\", credential = \"host/work\" }}\n"
    ))?;
    let (url, served) = exchanges(fresh_board_exchanges()).await?;
    let (said, code) =
        set_up(home.catalog.path(), "work", &home.credentials(), &url)
            .await
            .map_err(anyhow::Error::msg)?;
    served.await??;
    assert_eq!(code, 0, "{said}");
    assert_eq!(
        home.recorded_board()
            .map_err(anyhow::Error::msg)?
            .as_deref(),
        Some("PVT_new")
    );
    Ok(())
}

#[tokio::test]
async fn a_project_without_a_board_gets_one_named_after_its_title_with_its_statuses_and_its_id_in_home_toml()
-> anyhow::Result<()> {
    let home = Home::new("", "")?;
    let (url, served) = exchanges(fresh_board_exchanges()).await?;
    let (said, code) =
        set_up(home.catalog.path(), "work", &home.credentials(), &url)
            .await
            .map_err(anyhow::Error::msg)?;
    let bodies = sent(&served.await??)?;
    assert_eq!(code, 0, "{said}");
    assert_eq!(
        bodies[0]["variables"],
        json!({"owner":"U_owner","repository":"R_work","title":"Work board"})
    );
    assert_eq!(bodies[1]["variables"], json!({"board":"PVT_new"}));
    assert_eq!(
        bodies[2]["variables"],
        json!({"field":"PVTSSF_status","options":[
            option(None, "open", "GRAY", "idle"),
            option(None, "ready", "BLUE", "startable"),
            option(None, "active", "YELLOW", "active"),
            option(None, "review", "PURPLE", "review"),
            option(Some("98236657"), "done", "GREEN", ""),
            option(None, "dropped", "GRAY", "dropped"),
        ]})
    );
    let gray = |name: &str| option(None, name, "GRAY", "");
    assert_eq!(
        bodies[3]["variables"],
        json!({"board":"PVT_new","name":"Stage","options":[
            gray("intake"), gray("shape"), gray("spec"), gray("slice"),
            gray("build"), gray("review"), gray("land"),
        ]})
    );
    assert_eq!(
        bodies[4]["variables"],
        json!({"board":"PVT_new","name":"Priority","options":[
            gray("low"), gray("normal"), gray("high"), gray("urgent"),
        ]})
    );
    assert_eq!(
        bodies[5]["variables"],
        json!({"board":"PVT_new","c0":"I_one","c1":"I_three"})
    );
    assert!(
        said.contains(
            "Stage options: intake, shape, spec, slice, build, review, land"
        ),
        "{said}"
    );
    assert_eq!(
        home.recorded_board()
            .map_err(anyhow::Error::msg)?
            .as_deref(),
        Some("PVT_new")
    );
    assert!(said.contains("added 2 open issues"), "{said}");
    assert!(
        said.contains("board workflow Item reopened is off; turn it on at https://github.com/users/owner/projects/3/workflows"),
        "{said}"
    );
    Ok(())
}

#[tokio::test]
async fn after_a_status_is_added_the_sync_adds_its_option_and_sends_every_existing_option_back_with_its_id()
-> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let before = home.home_file()?;
    let existing = json!([
        {"id":"o1","name":"open","color":"GRAY","description":"idle"},
        {"id":"o3","name":"active","color":"YELLOW","description":"active"},
        {"id":"o4","name":"review","color":"PURPLE","description":"review"},
        {"id":"o5","name":"done","color":"GREEN","description":"terminal"},
        {"id":"o6","name":"dropped","color":"GRAY","description":"dropped"}
    ]);
    let (url, served) = exchanges(vec![
        graphql(&view(&existing, &json!([]))),
        graphql(&json!({"data":{"updateProjectV2Field":{"projectV2Field":{"id":"PVTSSF_status"}}}})),
        graphql(&created_field()),
        graphql(&created_field()),
        rest(OPEN, &json!([])),
    ])
    .await?;
    set_up(home.catalog.path(), "work", &home.credentials(), &url)
        .await
        .map_err(anyhow::Error::msg)?;
    let bodies = sent(&served.await??)?;
    assert_eq!(
        bodies[1]["variables"]["options"],
        json!([
            option(Some("o1"), "open", "GRAY", "idle"),
            option(None, "ready", "BLUE", "startable"),
            option(Some("o3"), "active", "YELLOW", "active"),
            option(Some("o4"), "review", "PURPLE", "review"),
            option(Some("o5"), "done", "GREEN", "terminal"),
            option(Some("o6"), "dropped", "GRAY", "dropped"),
        ])
    );
    assert_eq!(home.home_file()?, before);
    Ok(())
}

#[tokio::test]
async fn a_project_whose_tracker_names_a_board_gets_no_new_board_and_keeps_its_option_ids()
-> anyhow::Result<()> {
    let statuses = [
        ("backlog", "idle", "gray"),
        ("ready", "startable", "blue"),
        ("in-progress", "active", "yellow"),
        ("in-review", "review", "purple"),
        ("done", "terminal", "green"),
        ("not-planned", "dropped", "gray"),
    ]
    .iter()
    .map(|(name, role, colour)| {
        format!("\n[[projects.{PROJECT}.status]]\nname = \"{name}\"\nrole = \"{role}\"\ncolour = \"{colour}\"\n")
    })
    .collect::<Vec<_>>()
    .concat();
    let home = Home::new("board = \"PVT_adopted\"\n", &statuses)?;
    let existing = json!([
        {"id":"7788d3c8","name":"Backlog","color":"GRAY","description":"Awaiting scope"},
        {"id":"72e8f45b","name":"Ready","color":"BLUE","description":"Scoped"},
        {"id":"63989969","name":"Blocked","color":"RED","description":"Blocked"},
        {"id":"c447b4f3","name":"In progress","color":"YELLOW","description":"Assigned"},
        {"id":"dddb676f","name":"In review","color":"PURPLE","description":"A PR"},
        {"id":"1810ab04","name":"Done","color":"GREEN","description":"Closed"}
    ]);
    let (url, served) = exchanges(vec![
        graphql(&view(&existing, &json!([
            {"name":"Auto-add to project","enabled":true},
            {"name":"Item reopened","enabled":true}
        ]))),
        graphql(&json!({"data":{"updateProjectV2Field":{"projectV2Field":{"id":"PVTSSF_status"}}}})),
        graphql(&created_field()),
        graphql(&created_field()),
        rest(OPEN, &json!([])),
    ])
    .await?;
    let (said, _) =
        set_up(home.catalog.path(), "work", &home.credentials(), &url)
            .await
            .map_err(anyhow::Error::msg)?;
    let bodies = sent(&served.await??)?;
    assert_eq!(bodies[0]["variables"], json!({"board":"PVT_adopted"}));
    assert_eq!(
        bodies[1]["variables"]["options"],
        json!([
            option(Some("7788d3c8"), "backlog", "GRAY", "Awaiting scope"),
            option(Some("72e8f45b"), "ready", "BLUE", "Scoped"),
            option(Some("c447b4f3"), "in-progress", "YELLOW", "Assigned"),
            option(Some("dddb676f"), "in-review", "PURPLE", "A PR"),
            option(Some("1810ab04"), "done", "GREEN", "Closed"),
            option(None, "not-planned", "GRAY", "dropped"),
        ])
    );
    assert!(said.contains("removed status options: Blocked"), "{said}");
    assert!(!said.contains("board workflow"), "{said}");
    Ok(())
}

#[tokio::test]
async fn a_board_whose_item_reopened_workflow_is_off_makes_access_name_it_and_the_boards_url()
-> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let (url, served) = exchanges(vec![
        rest("/repos/owner/work", &repository()),
        rest("/repos/owner/work/issues?per_page=1", &json!([])),
        graphql(&view(
            &json!([]),
            &json!([
                {"name":"Auto-add to project","enabled":true},
                {"name":"Item closed","enabled":true}
            ]),
        )),
        super::fields::issue_types(&[
            "Task", "Spec", "Decision", "Review", "Bug",
        ]),
    ])
    .await?;
    let (report, code) =
        inspect_project(home.catalog.path(), "work", &home.credentials(), &url)
            .await
            .map_err(anyhow::Error::msg)?;
    served.await??;
    assert_eq!(
        report,
        "issues: accessible\nboard: accessible at https://github.com/users/owner/projects/3\nboard workflow Item reopened is off; turn it on at https://github.com/users/owner/projects/3/workflows\nissue types: one per kind\n"
    );
    assert_eq!(code, 0);
    Ok(())
}

#[tokio::test]
async fn access_refuses_a_board_credential_bound_to_another_account()
-> anyhow::Result<()> {
    let home = Home::new("board = \"PVT_work\"\n", "")?;
    let path = home.data.path().join("project-credentials.toml");
    std::fs::write(
        &path,
        CREDENTIALS.replace("account = \"owner\"", "account = \"someone\""),
    )?;
    let (url, served) = exchanges(vec![
        rest("/repos/owner/work", &repository()),
        rest("/repos/owner/work/issues?per_page=1", &json!([])),
        super::fields::issue_types(&["Task"]),
    ])
    .await?;
    let (report, code) =
        inspect_project(home.catalog.path(), "work", &home.credentials(), &url)
            .await
            .map_err(anyhow::Error::msg)?;
    served.await??;
    assert_eq!(
        report,
        "issues: accessible\nboard: permission denied\nissue types: no type is named after the kinds spec, decision, review, bug; add them in the account's settings under Issue types\n"
    );
    assert_eq!(code, 1);
    Ok(())
}

#[tokio::test]
async fn board_calls_take_only_an_account_classic_or_oauth_credential_and_issue_calls_only_a_repository_one()
-> anyhow::Result<()> {
    use github::access::{AccessError, Repository};
    let home = Home::new("", "")?;
    let path = home.data.path().join("project-credentials.toml");
    let repository = Repository::parse("owner/work")?;
    let mut issues = super::selection("owner/work");
    issues.credential = home::backend::CredentialRef::try_from(String::from(
        "fleet/github-boards-owner",
    ))
    .ok();
    assert!(home.credentials().connect_board(&repository).is_ok());
    assert!(matches!(
        home.credentials().connect(&issues),
        Err(AccessError::PermissionDenied)
    ));
    for (from, to, refused) in [
        (
            "kind = \"classic\"",
            "kind = \"fine_grained\"",
            AccessError::InvalidConfiguration,
        ),
        (
            "account = \"owner\"",
            "repository = \"owner/work\"",
            AccessError::PermissionDenied,
        ),
        (
            "account = \"owner\"",
            "account = \"owner\"\nrepository = \"owner/work\"",
            AccessError::InvalidConfiguration,
        ),
    ] {
        std::fs::write(&path, CREDENTIALS.replace(from, to))?;
        assert!(
            matches!(home.credentials().connect_board(&repository), Err(error) if error == refused),
            "{to}"
        );
    }
    std::fs::write(&path, CREDENTIALS)?;
    assert!(
        home.credentials()
            .export_for_fleet("fleet/github-boards-owner")
            .is_ok()
    );
    Ok(())
}
