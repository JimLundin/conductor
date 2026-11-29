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
