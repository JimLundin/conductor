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
fn a_home_with_only_flow_toml_and_projects_still_passes_check()
-> std::io::Result<()> {
    let scratch = Scratch::new("folders");
    let root = &scratch.0;
    let project = root.join("projects").join(PROJECT);
    fs::create_dir_all(&project)?;
    fs::create_dir_all(root.join("docs/agents"))?;
    fs::write(root.join("docs/agents/flow.toml"), FLOW)?;
    fs::write(
        project.join("project.toml"),
        "name = \"notes\"\ntitle = \"Notes\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n",
    )?;
    git(root, &["init", "-q", "-b", "main"])?;
    git(root, &["add", "."])?;
    git(root, &["commit", "-q", "-m", "first"])?;
    let id = opened(root)?;

    assert!(project.join("issues").join(format!("{id}.md")).is_file());
    assert_eq!(home(root, &["check"])?, "0 errors, 0 warnings\n");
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
