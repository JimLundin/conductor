use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const FLOW: &str = include_str!("../../home/src/flow/test-flow.toml");
const PROJECT: &str = "7w85je";
const CHECKED_OUT: &str = "3rf9cf";
const PROSE: &str = r#"{"title": "Why a store", "blocks": [{"prose": {"text": "The core decides; the store keeps."}}]}"#;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        Self(
            std::env::temp_dir()
                .join(format!("home-file-{name}-{}", std::process::id())),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.0);
    }
}

fn git(at: &Path, args: &[&str]) -> std::io::Result<String> {
    let ran = Command::new("git")
        .arg("-C")
        .arg(at)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(args)
        .output()?;
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    Ok(String::from_utf8_lossy(&ran.stdout).trim().to_owned())
}

fn ran(root: &Path, args: &[&str]) -> std::io::Result<(bool, String)> {
    let ran = Command::new(env!("CARGO_BIN_EXE_home"))
        .args(args)
        .current_dir(root)
        .env("HOME", root.join("user"))
        .env("XDG_CONFIG_HOME", root.join("user"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME_BY", "devbox·test")
        .output()?;
    Ok((
        ran.status.success(),
        String::from_utf8_lossy(&ran.stdout).into_owned(),
    ))
}

fn home(root: &Path, args: &[&str]) -> std::io::Result<String> {
    let (succeeded, said) = ran(root, args)?;
    assert!(succeeded, "{said}");
    Ok(said)
}

fn repository(at: &Path, file: &str) -> std::io::Result<String> {
    fs::create_dir_all(at)?;
    fs::write(at.join(file), "")?;
    git(at, &["init", "-q", "-b", "main"])?;
    git(at, &["add", "."])?;
    git(at, &["commit", "-q", "-m", "first"])?;
    git(at, &["rev-parse", "HEAD"])
}

fn home_file(projects: &str) -> String {
    format!("{FLOW}\n{projects}")
}

fn notes_project() -> String {
    format!(
        "[projects.{PROJECT}]\nname = \"notes\"\ntitle = \"Notes\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n"
    )
}

fn committed_home(name: &str, projects: &str) -> std::io::Result<Scratch> {
    let scratch = Scratch::new(name);
    let root = &scratch.0;
    fs::create_dir_all(root)?;
    fs::write(root.join("home.toml"), home_file(projects))?;
    git(root, &["init", "-q", "-b", "main"])?;
    git(root, &["add", "."])?;
    git(root, &["commit", "-q", "-m", "first"])?;
    Ok(scratch)
}

fn opened(root: &Path) -> std::io::Result<String> {
    let said = home(root, &["issue", "new", "notes", "task", "First"])?;
    Ok(said
        .trim_end()
        .strip_prefix("wrote notes ")
        .unwrap_or_default()
        .to_owned())
}

#[test]
fn a_home_with_only_home_toml_passes_check_and_lists_every_project_with_its_checkout()
-> std::io::Result<()> {
    let scratch = Scratch::new("repos");
    let root = &scratch.0;
    let app = repository(&root.join("apps/app"), "README.md")?;
    fs::write(
        root.join("home.toml"),
        home_file(&format!(
            "{}\n[projects.{CHECKED_OUT}]\nname = \"app\"\ntitle = \"App\"\nroot = \"{app}\"\n",
            notes_project()
        )),
    )?;

    assert_eq!(home(root, &["check"])?, "0 errors, 0 warnings\n");
    assert_eq!(
        home(root, &["repos"])?,
        format!(
            "{:<22} apps/app: main\n{:<22} not checked out here\n",
            "app", "notes"
        )
    );
    assert!(!root.join("projects").exists());
    assert!(!root.join("docs").exists());
    Ok(())
}

#[test]
fn scan_adds_a_project_to_a_home_toml_that_writes_its_projects_inline()
-> std::io::Result<()> {
    let scratch = Scratch::new("inline-scan");
    let root = &scratch.0;
    repository(&root.join("apps/app"), "Cargo.toml")?;
    fs::write(
        root.join("home.toml"),
        format!(
            "projects = {{ {PROJECT} = {{ name = \"notes\", title = \"Notes\", root = \"e22b7f7b2976650400965d4147ba771675f96076\" }} }}\n{FLOW}"
        ),
    )?;

    home(root, &["repos", "scan"])?;

    assert_eq!(home(root, &["check"])?, "0 errors, 0 warnings\n");
    assert_eq!(
        home(root, &["repos"])?,
        format!(
            "{:<22} apps/app: main\n{:<22} not checked out here\n",
            "app", "notes"
        )
    );
    Ok(())
}

#[test]
fn a_project_without_its_own_statuses_moves_on_the_default_board()
-> std::io::Result<()> {
    let scratch = committed_home("move", &notes_project())?;
    let root = &scratch.0;
    let id = opened(root)?;

    home(root, &["issue", "move", "notes", &id, "status", "ready"])?;
    let shown: serde_json::Value =
        serde_json::from_str(&home(root, &["issue", "show", "notes", &id])?)?;
    assert_eq!(
        shown["record"]["state"]["Valid"]["issue"]["status"],
        "ready"
    );
    Ok(())
}

#[test]
fn a_markdown_issue_is_written_under_issues_of_its_project_and_listed_from_there()
-> std::io::Result<()> {
    let scratch = committed_home("issues", &notes_project())?;
    let root = &scratch.0;
    let id = opened(root)?;

    assert!(
        root.join("issues")
            .join(PROJECT)
            .join(format!("{id}.md"))
            .is_file(),
        "{id}"
    );
    assert!(!root.join("projects").exists());
    let listed: serde_json::Value =
        serde_json::from_str(&home(root, &["issue", "list", "notes"])?)?;
    let ids: Vec<&str> = listed["records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|record| record["state"]["Valid"]["issue"]["id"].as_str())
        .collect();
    assert_eq!(ids, [id.as_str()]);
    Ok(())
}

#[test]
fn a_home_that_still_has_flow_toml_or_projects_fails_check_naming_home_toml()
-> std::io::Result<()> {
    for (name, left, named) in [
        ("flow", "docs/agents/flow.toml", "docs/agents/flow.toml"),
        ("projects", "projects/a1b2c3/project.toml", "projects/"),
    ] {
        let scratch = committed_home(name, &notes_project())?;
        let root = &scratch.0;
        let path = root.join(left);
        fs::create_dir_all(path.parent().unwrap_or(root))?;
        fs::write(path, FLOW)?;

        let (succeeded, said) = ran(root, &["check"])?;
        assert!(!succeeded, "{said}");
        assert!(
            said.lines()
                .any(|line| line.contains(named) && line.contains("home.toml")),
            "{said}"
        );
    }
    Ok(())
}

#[test]
fn a_problem_in_a_project_table_is_named_by_its_place_in_home_toml()
-> std::io::Result<()> {
    let scratch = Scratch::new("problem");
    let root = &scratch.0;
    fs::create_dir_all(root)?;
    fs::write(
        root.join("home.toml"),
        home_file(&format!(
            "[projects.{PROJECT}]\nname = \"notes\"\ntitle = \"Notes\"\nroot = \"not a commit\"\n"
        )),
    )?;

    let (succeeded, said) = ran(root, &["repos"])?;
    assert!(succeeded, "{said}");
    assert_eq!(
        said,
        format!(
            "home: home.toml [projects.{PROJECT}]: root is not a commit id\n"
        )
    );
    Ok(())
}

#[test]
fn a_github_tracker_table_may_name_its_board() -> std::io::Result<()> {
    let scratch = Scratch::new("board");
    let root = &scratch.0;
    fs::create_dir_all(root)?;
    fs::write(
        root.join("home.toml"),
        home_file(&format!(
            "{}[projects.{PROJECT}.backends.tracker]\nadapter = \"github\"\nresource = \"owner/notes\"\nboard = \"PVT_kwHOAB\"\n",
            notes_project()
        )),
    )?;

    assert_eq!(
        home(root, &["repos"])?,
        format!("{:<22} not checked out here\n", "notes")
    );
    Ok(())
}

#[test]
fn scan_adds_a_project_table_to_home_toml() -> std::io::Result<()> {
    let scratch = Scratch::new("scan");
    let root = &scratch.0;
    let two = repository(&root.join("apps/Two"), "Cargo.toml")?;
    let before = home_file(&notes_project());
    fs::write(root.join("home.toml"), &before)?;
    fs::write(
        root.join("AGENTS.md"),
        "<!-- repos:start -->\n<!-- repos:end -->\n",
    )?;

    let said = home(root, &["repos", "scan"])?;
    let after = fs::read_to_string(root.join("home.toml"))?;
    let added = after
        .strip_prefix(&before)
        .ok_or_else(|| std::io::Error::other(after.clone()))?;
    let id = added
        .strip_prefix("\n[projects.")
        .and_then(|rest| rest.split_once(']'))
        .map(|(id, _)| id)
        .ok_or_else(|| std::io::Error::other(added.to_owned()))?;
    assert_eq!(
        added,
        format!(
            "\n[projects.{id}]\nname = \"two\"\ntitle = \"Two\"\nroot = \"{two}\"\nprofiles = [\"rust\"]\n"
        )
    );
    assert_eq!(
        said,
        format!(
            "added two as home.toml [projects.{id}] from apps/Two\nnotes\ntwo\n"
        )
    );
    assert!(fs::read_to_string(root.join("AGENTS.md"))?.starts_with(
        "<!-- repos:start (generated by home repos scan from home.toml) -->\n"
    ));
    assert!(!root.join("projects").exists());
    assert_eq!(
        home(root, &["repos"])?,
        format!(
            "{:<22} not checked out here\n{:<22} apps/Two: main\n",
            "notes", "two"
        )
    );
    Ok(())
}

#[test]
fn a_markdown_issue_s_canvas_is_kept_in_its_folder_under_issues()
-> std::io::Result<()> {
    let scratch = committed_home("canvas", &notes_project())?;
    let root = &scratch.0;
    let id = opened(root)?;
    fs::write(root.join(".git/info/exclude"), "/why.json\n")?;
    fs::write(root.join("why.json"), PROSE)?;

    home(
        root,
        &["canvas", "put", "notes", &id, "why", "--file", "why.json"],
    )?;
    assert!(
        root.join("issues")
            .join(PROJECT)
            .join(&id)
            .join("why.json")
            .is_file()
    );
    assert!(
        home(root, &["canvas", "show", "notes", &id, "why"])?
            .contains("Why a store")
    );
    assert_eq!(home(root, &["check"])?, "0 errors, 0 warnings\n");
    Ok(())
}

const ROOT: &str = "e22b7f7b2976650400965d4147ba771675f96076";

fn board(project: &str, statuses: &[(&str, &str, &str)]) -> String {
    statuses
        .iter()
        .map(|(name, role, colour)| {
            format!(
                "\n[[projects.{project}.status]]\nname = \"{name}\"\nrole = \"{role}\"\ncolour = \"{colour}\"\n"
            )
        })
        .collect::<Vec<String>>()
        .concat()
}

fn rounds_board(project: &str) -> String {
    board(
        project,
        &[
            ("open", "idle", "gray"),
            ("ready", "startable", "blue"),
            ("in-round", "active", "yellow"),
            ("checking", "review", "purple"),
            ("done", "terminal", "green"),
            ("dropped", "dropped", "gray"),
        ],
    )
}

fn app_project() -> String {
    format!(
        "\n[projects.{CHECKED_OUT}]\nname = \"app\"\ntitle = \"App\"\nroot = \"{ROOT}\"\n"
    )
}

fn opened_in(root: &Path, project: &str) -> std::io::Result<String> {
    let said = home(root, &["issue", "new", project, "task", "First"])?;
    Ok(said
        .trim_end()
        .strip_prefix(&format!("wrote {project} "))
        .unwrap_or_default()
        .to_owned())
}

fn status_of(root: &Path, project: &str, id: &str) -> std::io::Result<String> {
    let shown: serde_json::Value =
        serde_json::from_str(&home(root, &["issue", "show", project, id])?)?;
    Ok(shown["record"]["state"]["Valid"]["issue"]["status"]
        .as_str()
        .unwrap_or_default()
        .to_owned())
}

#[test]
fn a_project_s_own_board_accepts_its_status_and_a_default_board_project_refuses_it_naming_its_board()
-> std::io::Result<()> {
    let scratch = committed_home(
        "own-board",
        &format!(
            "{}{}{}",
            notes_project(),
            rounds_board(PROJECT),
            app_project()
        ),
    )?;
    let root = &scratch.0;
    let notes = opened_in(root, "notes")?;
    let app = opened_in(root, "app")?;

    home(
        root,
        &["issue", "move", "notes", &notes, "status", "in-round"],
    )?;
    assert_eq!(status_of(root, "notes", &notes)?, "in-round");
    let (succeeded, said) =
        ran(root, &["issue", "move", "app", &app, "status", "in-round"])?;
    assert!(!succeeded, "{said}");
    assert!(
        said.contains(
            "no status is called in-round; its project's board has open, ready, active, review, done, dropped"
        ),
        "{said}"
    );
    assert_eq!(status_of(root, "app", &app)?, "open");
    Ok(())
}

#[test]
fn a_board_with_no_terminal_status_fails_check_naming_the_project_and_the_role()
-> std::io::Result<()> {
    let scratch = committed_home(
        "no-terminal",
        &format!(
            "{}{}",
            notes_project(),
            board(
                PROJECT,
                &[
                    ("open", "idle", "gray"),
                    ("ready", "startable", "blue"),
                    ("active", "active", "yellow"),
                    ("review", "review", "purple"),
                    ("dropped", "dropped", "gray"),
                ],
            )
        ),
    )?;

    let (succeeded, said) = ran(&scratch.0, &["check"])?;
    assert!(!succeeded, "{said}");
    assert!(
        said.contains(&format!(
            "home.toml [projects.{PROJECT}]: status: no status has the role \"terminal\""
        )),
        "{said}"
    );
    Ok(())
}

#[test]
fn a_status_coloured_amber_fails_check_listing_github_s_eight_colours()
-> std::io::Result<()> {
    let scratch = committed_home(
        "amber",
        &format!(
            "{}{}",
            notes_project(),
            rounds_board(PROJECT).replace("yellow", "amber")
        ),
    )?;

    let (succeeded, said) = ran(&scratch.0, &["check"])?;
    assert!(!succeeded, "{said}");
    assert!(said.contains("amber"), "{said}");
    assert!(
        said.contains(
            "`gray`, `blue`, `green`, `yellow`, `orange`, `red`, `pink`, `purple`"
        ),
        "{said}"
    );
    Ok(())
}

#[test]
fn after_a_board_drops_review_check_names_every_issue_still_in_review()
-> std::io::Result<()> {
    let scratch = committed_home("dropped-review", &notes_project())?;
    let root = &scratch.0;
    let first = opened_in(root, "notes")?;
    let second = opened_in(root, "notes")?;
    let left = opened_in(root, "notes")?;
    for id in [&first, &second] {
        home(root, &["issue", "move", "notes", id, "status", "review"])?;
    }
    let without_review = board(
        PROJECT,
        &[
            ("open", "idle", "gray"),
            ("ready", "startable", "blue"),
            ("active", "active", "yellow"),
            ("checking", "review", "purple"),
            ("done", "terminal", "green"),
            ("dropped", "dropped", "gray"),
        ],
    );
    fs::write(
        root.join("home.toml"),
        home_file(&format!("{}{without_review}", notes_project())),
    )?;

    let (succeeded, said) = ran(root, &["check"])?;
    assert!(!succeeded, "{said}");
    for id in [&first, &second] {
        assert!(
            said.contains(&format!(
                "error  notes {id}  status: no status is called \"review\"\n"
            )),
            "{said}"
        );
    }
    assert!(!said.contains(&left), "{said}");
    Ok(())
}

#[test]
fn a_blocker_in_another_project_s_own_review_status_lets_work_start()
-> std::io::Result<()> {
    let scratch = committed_home(
        "blocker",
        &format!(
            "{}{}{}",
            notes_project(),
            rounds_board(PROJECT),
            app_project()
        ),
    )?;
    let root = &scratch.0;
    let blocker = opened_in(root, "notes")?;
    let work = opened_in(root, "app")?;
    home(
        root,
        &["issue", "move", "notes", &blocker, "status", "checking"],
    )?;
    home(
        root,
        &[
            "issue",
            "set",
            "app",
            &work,
            &format!("blocked_by=notes {blocker}"),
        ],
    )?;

    let said =
        home(root, &["issue", "move", "app", &work, "status", "active"])?;
    assert!(!said.contains("Work starts once"), "{said}");
    assert_eq!(status_of(root, "app", &work)?, "active");
    assert_eq!(home(root, &["check"])?, "0 errors, 0 warnings\n");
    Ok(())
}

fn milestones(root: &Path) -> std::io::Result<serde_json::Value> {
    milestones_of(root, "notes")
}

fn milestones_of(
    root: &Path,
    project: &str,
) -> std::io::Result<serde_json::Value> {
    Ok(serde_json::from_str(&home(
        root,
        &["milestone", "list", project],
    )?)?)
}

fn titles(listed: &serde_json::Value) -> Vec<String> {
    listed["milestones"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|milestone| milestone["title"].as_str())
        .map(String::from)
        .collect()
}

#[test]
fn a_new_milestone_is_a_file_under_its_project_s_milestones_and_lists_from_there()
-> std::io::Result<()> {
    let scratch = committed_home("milestone-new", &notes_project())?;
    let root = &scratch.0;

    home(root, &["milestone", "new", "notes", "1. Tables"])?;

    let folder = root.join("issues").join(PROJECT).join("milestones");
    let files: Vec<String> = fs::read_dir(&folder)?
        .map(|entry| entry.map(|found| found.file_name()))
        .map(|name| name.map(|text| text.to_string_lossy().into_owned()))
        .collect::<std::io::Result<_>>()?;
    assert!(
        matches!(files.as_slice(), [file] if file.len() == "0v29xv1q.md".len()
            && Path::new(file).extension().is_some_and(|ext| ext == "md")),
        "{files:?}"
    );
    assert_eq!(
        milestones(root)?,
        serde_json::json!({"milestones": [{
            "title": "1. Tables",
            "due": null,
            "state": "open",
            "description": "",
            "open": 0,
            "closed": 0,
        }]})
    );
    assert_eq!(git(root, &["status", "--porcelain"])?, "");
    assert_eq!(home(root, &["check"])?, "0 errors, 0 warnings\n");
    Ok(())
}

#[test]
fn milestones_list_by_due_date_then_by_title() -> std::io::Result<()> {
    let scratch = committed_home("milestone-order", &notes_project())?;
    let root = &scratch.0;

    home(root, &["milestone", "new", "notes", "2. Loading"])?;
    home(root, &["milestone", "new", "notes", "1. Tables"])?;
    home(
        root,
        &["milestone", "new", "notes", "3. Sound", "due=2026-12-01"],
    )?;

    assert_eq!(
        titles(&milestones(root)?),
        ["3. Sound", "1. Tables", "2. Loading"]
    );
    Ok(())
}

#[test]
fn a_closed_milestone_shows_its_state_due_date_and_description()
-> std::io::Result<()> {
    let scratch = committed_home("milestone-close", &notes_project())?;
    let root = &scratch.0;
    let description = root.join("beta.md");
    fs::write(&description, "The tables load from the disc.\n")?;
    let file = description.to_string_lossy().into_owned();

    home(
        root,
        &[
            "milestone",
            "new",
            "notes",
            "Beta",
            "due=2026-12-01",
            "--file",
            &file,
        ],
    )?;
    home(
        root,
        &["milestone", "close", "notes", "Beta", "Every table loads"],
    )?;

    let shown: serde_json::Value = serde_json::from_str(&home(
        root,
        &["milestone", "show", "notes", "Beta"],
    )?)?;
    assert_eq!(
        shown,
        serde_json::json!({
            "title": "Beta",
            "due": "2026-12-01",
            "state": "closed",
            "description": "The tables load from the disc.",
        })
    );
    assert_eq!(
        git(root, &["log", "-1", "--format=%s"])?,
        "Close milestone Beta: Every table loads"
    );
    Ok(())
}

#[test]
fn a_milestone_named_by_a_title_the_project_lacks_is_refused_naming_its_milestones()
-> std::io::Result<()> {
    let scratch = committed_home("milestone-unknown", &notes_project())?;
    let root = &scratch.0;
    home(root, &["milestone", "new", "notes", "Beta"])?;

    let (succeeded, said) =
        ran(root, &["milestone", "show", "notes", "Gamma"])?;
    assert!(!succeeded, "{said}");
    assert_eq!(
        said,
        "home: notes has no milestone \"Gamma\"; its milestones are \"Beta\"\n"
    );
    let (twice, again) = ran(root, &["milestone", "new", "notes", "Beta"])?;
    assert!(!twice, "{again}");
    assert_eq!(again, "home: notes already has a milestone \"Beta\"\n");
    Ok(())
}

fn opened_as(root: &Path, args: &[&str]) -> std::io::Result<String> {
    let said = home(root, args)?;
    Ok(said
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("wrote notes "))
        .unwrap_or_default()
        .to_owned())
}

fn spec_with_task(root: &Path) -> std::io::Result<(String, String)> {
    let spec = opened_as(root, &["issue", "new", "notes", "spec", "Tables"])?;
    let task = opened_as(
        root,
        &[
            "issue",
            "new",
            "notes",
            "task",
            "Load tables",
            &format!("parent={spec}"),
        ],
    )?;
    Ok((spec, task))
}

fn counted(listed: &serde_json::Value) -> Vec<(String, u64, u64)> {
    listed["milestones"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|milestone| {
            (
                milestone["title"].as_str().unwrap_or_default().to_owned(),
                milestone["open"].as_u64().unwrap_or(u64::MAX),
                milestone["closed"].as_u64().unwrap_or(u64::MAX),
            )
        })
        .collect()
}

#[test]
fn a_spec_s_milestone_counts_the_spec_and_each_of_its_children()
-> std::io::Result<()> {
    let scratch = committed_home("milestone-members", &notes_project())?;
    let root = &scratch.0;
    home(root, &["milestone", "new", "notes", "Alpha"])?;
    home(root, &["milestone", "new", "notes", "Beta"])?;
    let (spec, _task) = spec_with_task(root)?;
    let done = opened_as(
        root,
        &[
            "issue",
            "new",
            "notes",
            "decision",
            "Which format",
            &format!("parent={spec}"),
        ],
    )?;
    home(root, &["issue", "move", "notes", &done, "status", "done"])?;
    let standalone =
        opened_as(root, &["issue", "new", "notes", "bug", "Crash"])?;

    home(root, &["issue", "set", "notes", &spec, "milestone=Beta"])?;
    home(
        root,
        &["issue", "set", "notes", &standalone, "milestone=Alpha"],
    )?;

    assert_eq!(
        counted(&milestones(root)?),
        [(String::from("Alpha"), 1, 0), (String::from("Beta"), 2, 1),]
    );
    Ok(())
}

#[test]
fn a_milestone_the_project_lacks_is_refused_naming_the_project_s_milestones()
-> std::io::Result<()> {
    let scratch = committed_home("milestone-unknown-set", &notes_project())?;
    let root = &scratch.0;
    home(root, &["milestone", "new", "notes", "Beta"])?;
    home(root, &["milestone", "new", "notes", "Alpha"])?;
    let (spec, _task) = spec_with_task(root)?;

    let (succeeded, said) =
        ran(root, &["issue", "set", "notes", &spec, "milestone=Gamma"])?;

    assert!(!succeeded, "{said}");
    assert_eq!(
        said,
        "home: notes has no milestone \"Gamma\"; its milestones are \"Alpha\", \"Beta\"\n"
    );
    assert_eq!(counted(&milestones(root)?)[1], (String::from("Beta"), 0, 0));
    Ok(())
}

#[test]
fn a_milestone_on_a_spec_s_task_is_refused_naming_the_spec()
-> std::io::Result<()> {
    let scratch = committed_home("milestone-child", &notes_project())?;
    let root = &scratch.0;
    home(root, &["milestone", "new", "notes", "Beta"])?;
    let (spec, task) = spec_with_task(root)?;

    let (succeeded, said) =
        ran(root, &["issue", "set", "notes", &task, "milestone=Beta"])?;

    assert!(!succeeded, "{said}");
    assert_eq!(
        said,
        format!(
            "home: notes {task} follows the milestone of its spec notes {spec} and takes none of its own\n"
        )
    );
    Ok(())
}

#[test]
fn check_reports_a_child_s_own_milestone_and_one_the_project_lacks()
-> std::io::Result<()> {
    let scratch = committed_home("milestone-check", &notes_project())?;
    let root = &scratch.0;
    home(root, &["milestone", "new", "notes", "Beta"])?;
    let (spec, task) = spec_with_task(root)?;
    for (id, title) in [(&spec, "Gamma"), (&task, "Beta")] {
        let file = root.join("issues").join(PROJECT).join(format!("{id}.md"));
        let text = fs::read_to_string(&file)?;
        let held = text.replacen(
            "\ncreated = ",
            &format!("\nmilestone = \"{title}\"\ncreated = "),
            1,
        );
        assert_ne!(held, text, "{text}");
        fs::write(&file, held)?;
    }

    let (succeeded, said) = ran(root, &["check"])?;

    assert!(!succeeded, "{said}");
    assert!(
        said.contains(&format!(
            "error  notes {spec}  notes has no milestone \"Gamma\"; its milestones are \"Beta\"\n"
        )),
        "{said}"
    );
    assert!(
        said.contains(&format!(
            "error  notes {task}  follows the milestone of its spec notes {spec} and takes none of its own\n"
        )),
        "{said}"
    );
    Ok(())
}

#[test]
fn check_warns_of_a_closed_milestone_that_still_has_an_open_issue()
-> std::io::Result<()> {
    let scratch = committed_home("milestone-closed", &notes_project())?;
    let root = &scratch.0;
    home(root, &["milestone", "new", "notes", "Beta"])?;
    let (spec, task) = spec_with_task(root)?;
    home(root, &["issue", "set", "notes", &spec, "milestone=Beta"])?;
    home(root, &["issue", "move", "notes", &spec, "status", "done"])?;
    home(root, &["milestone", "close", "notes", "Beta", "Shipped"])?;

    let said = home(root, &["check"])?;

    assert!(
        said.contains(&format!(
            "warn   notes milestone \"Beta\"  is closed but notes {task} is still open\n"
        )),
        "{said}"
    );
    Ok(())
}

fn spec_in_beta_with_an_app_task(
    name: &str,
) -> std::io::Result<(Scratch, String, String)> {
    let scratch =
        committed_home(name, &format!("{}{}", notes_project(), app_project()))?;
    let root = &scratch.0;
    home(root, &["milestone", "new", "notes", "Beta"])?;
    home(root, &["milestone", "new", "app", "Beta"])?;
    let spec = opened_as(root, &["issue", "new", "notes", "spec", "Tables"])?;
    let said = home(
        root,
        &[
            "issue",
            "new",
            "app",
            "task",
            "Load tables",
            &format!("parent=notes {spec}"),
        ],
    )?;
    let task = said
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("wrote app "))
        .unwrap_or_default()
        .to_owned();
    home(root, &["issue", "set", "notes", &spec, "milestone=Beta"])?;
    Ok((scratch, spec, task))
}

#[test]
fn a_task_in_another_project_counts_under_its_spec_s_project_s_milestone()
-> std::io::Result<()> {
    let (scratch, _spec, _task) =
        spec_in_beta_with_an_app_task("milestone-cross-count")?;
    let root = &scratch.0;

    assert_eq!(
        counted(&milestones_of(root, "notes")?),
        [(String::from("Beta"), 2, 0)]
    );
    assert_eq!(
        counted(&milestones_of(root, "app")?),
        [(String::from("Beta"), 0, 0)]
    );
    Ok(())
}

#[test]
fn closing_another_project_s_milestone_of_the_same_title_warns_of_no_task_of_the_spec()
-> std::io::Result<()> {
    let (scratch, _spec, task) =
        spec_in_beta_with_an_app_task("milestone-cross-closed")?;
    let root = &scratch.0;
    home(root, &["milestone", "close", "app", "Beta", "Shipped"])?;

    let said = home(root, &["check"])?;

    assert!(!said.contains(&task), "{said}");
    assert!(!said.contains("is closed but"), "{said}");
    Ok(())
}
