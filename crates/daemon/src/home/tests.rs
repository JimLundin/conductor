use super::{Actor, Destination, Homing, clone, remote_branch, run, text};
use home::canvas::{
    Block, Canvas, CanvasEntry, CanvasError, CanvasFile, CanvasKey, CanvasName,
};
use home::issue::Remote;
use home::{HomeRefusal, HomeResult, IssueId, IssueKey, ProjectId, UnixMillis};
use home_store::Memory;
use std::path::{Path, PathBuf};
use tokio::sync::watch;

type Outcome = Result<(), Box<dyn std::error::Error>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir()
            .join(format!("conductor-home-test-{}", ulid::Ulid::new()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn seed(path: &Path) -> Outcome {
    std::fs::create_dir(path)?;
    run(path, &["init", "-q", "-b", "main"]).await?;
    add_commit(path, "initial").await
}

async fn add_commit(path: &Path, message: &str) -> Outcome {
    run(
        path,
        &[
            "-c",
            "user.name=Tests",
            "-c",
            "user.email=tests@localhost",
            "commit",
            "-qm",
            message,
            "--allow-empty",
        ],
    )
    .await?;
    Ok(())
}

const FLOW: &str = include_str!("../../../../fixtures/home/test-flow.toml");
const PROJECT: &str = "7w85je";
fn slug(text: &str) -> Result<IssueId, &'static str> {
    home::tracker::Issuer::MARKDOWN.read(text).ok_or("issue id")
}

const DESIGNED: &str = "0v2n8dbb";
const BARE: &str = "0v2n8dbc";

fn written(at: u64, by: &str) -> Result<CanvasFile, CanvasError> {
    Ok(CanvasFile {
        written: UnixMillis(at),
        by: by.to_owned(),
        canvas: Canvas::new(
            format!("By {by}"),
            Vec::from([Block::Prose {
                text: String::from("The host serves it."),
            }]),
        )?,
    })
}

fn an_issue(issues: &Path, id: &str) -> std::io::Result<()> {
    std::fs::write(
        issues.join(format!("{id}.md")),
        format!(
            "+++\nid = \"{id}\"\ntitle = \"Draw it\"\nkind = \"task\"\n\
             status = \"open\"\ncreated = 2026-11-25T12:00:00Z\n+++\n"
        ),
    )
}

#[tokio::test]
async fn an_issue_with_two_canvases_and_a_broken_one_is_served_with_the_two_and_fetches_each()
-> Outcome {
    let scratch = Scratch::new()?;
    let clone = super::clone_of(&scratch.0);
    let issues = clone.join("issues").join(PROJECT);
    std::fs::create_dir_all(&issues)?;
    std::fs::write(
        clone.join("home.toml"),
        format!(
            "{FLOW}\n[projects.{PROJECT}]\nname = \"conductor\"\ntitle = \"Conductor\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n"
        ),
    )?;
    an_issue(&issues, DESIGNED)?;
    an_issue(&issues, BARE)?;
    let project = ProjectId::parse(PROJECT).ok_or("project id")?;
    let designed = slug(DESIGNED)?;
    let named = |name: &str| CanvasName::parse(name);
    let mut store = Memory::default();
    for (name, at, by) in [
        ("design", 10, "devbox·claude"),
        ("a-plan", 20, "laptop·codex"),
    ] {
        let key = CanvasKey {
            project,
            issue: designed.clone(),
            name: named(name)?,
        };
        store.keep(&key, &written(at, by)?);
    }
    store.spoil(
        CanvasKey {
            project,
            issue: designed.clone(),
            name: named("broken")?,
        },
        CanvasError::Json {
            reason: String::from("expected value"),
        },
    );
    let (shown, watched) = watch::channel(None);
    let mut actor = Actor::new(
        Homing {
            host: String::from("Tests"),
            data_dir: scratch.0.clone(),
            remote: Some(String::from("origin")),
            roots: Vec::new(),
            user: None,
            canvases: Box::new(store),
            connect: |_, _, _| Err(String::from("no tracker")),
            issuers: home::tracker::Issuers::default(),
        },
        shown,
    );
    actor.scan().await;
    let served = watched.borrow().clone().ok_or("no home was shown")?;
    let canvases = served
        .projects
        .iter()
        .flat_map(|project| project.issues.iter())
        .filter_map(home::issue::Observation::issue)
        .map(|issue| (issue.id.to_string(), issue.canvases.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        canvases,
        [
            (
                DESIGNED.to_owned(),
                Vec::from([
                    CanvasEntry {
                        name: named("a-plan")?,
                        written: UnixMillis(20),
                        by: String::from("laptop·codex"),
                    },
                    CanvasEntry {
                        name: named("design")?,
                        written: UnixMillis(10),
                        by: String::from("devbox·claude"),
                    },
                ])
            ),
            (BARE.to_owned(), Vec::new()),
        ]
    );
    let at = |id: IssueId| IssueKey { project, id };
    assert_eq!(
        actor.canvas(at(designed.clone()), named("a-plan")?).await,
        HomeResult::Canvas(written(20, "laptop·codex")?)
    );
    assert_eq!(
        actor.canvas(at(designed), named("missing")?).await,
        HomeResult::Refused(HomeRefusal::UnknownCanvas)
    );
    assert_eq!(
        actor.canvas(at(slug("00000003")?), named("design")?).await,
        HomeResult::Refused(HomeRefusal::UnknownIssue)
    );
    Ok(())
}

struct Unreachable(Memory);

impl home_store::CanvasStore for Unreachable {
    fn all(
        &self,
    ) -> Result<home::canvas::Held<CanvasKey>, home_store::StoreError> {
        self.0.all()
    }

    fn list(
        &self,
        project: &ProjectId,
        issue: &IssueId,
    ) -> Result<
        home::canvas::Held<Result<CanvasEntry, home::canvas::Broken>>,
        home_store::StoreError,
    > {
        self.0.list(project, issue)
    }

    fn get(
        &self,
        key: &CanvasKey,
    ) -> Result<Option<CanvasFile>, home_store::StoreError> {
        self.0.get(key)
    }

    fn put<'a>(
        &'a mut self,
        key: &'a CanvasKey,
        file: &'a CanvasFile,
    ) -> home_store::Putting<'a> {
        self.0.put(key, file)
    }
}

impl home_store::MilestoneStore for Unreachable {
    fn milestones(&self, _: ProjectId) -> home_store::Reading<'_> {
        Box::pin(async {
            Err(home_store::StoreError::Unavailable {
                reason: String::from("the tracker is unreachable"),
            })
        })
    }

    fn open<'a>(
        &'a mut self,
        project: ProjectId,
        milestone: &'a home::milestone::Milestone,
    ) -> home_store::Opening<'a> {
        self.0.open(project, milestone)
    }

    fn save<'a>(
        &'a mut self,
        project: ProjectId,
        record: &'a home::milestone::Record,
    ) -> home_store::Keeping<'a> {
        self.0.save(project, record)
    }
}

fn titled(
    title: &str,
    due: Option<home::milestone::Due>,
    state: home::milestone::State,
) -> home::milestone::Milestone {
    home::milestone::Milestone {
        title: String::from(title),
        due,
        state,
        description: String::new(),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Served {
    milestones: Vec<home::milestone::Entry>,
    failure: Option<String>,
}

fn write_milestone_home(scratch: &Scratch) -> std::io::Result<()> {
    let clone = super::clone_of(&scratch.0);
    let issues = clone.join("issues").join(PROJECT);
    std::fs::create_dir_all(&issues)?;
    std::fs::write(
        clone.join("home.toml"),
        format!(
            "{FLOW}\n[projects.{PROJECT}]\nname = \"conductor\"\ntitle = \"Conductor\"\nroot = \"e22b7f7b2976650400965d4147ba771675f96076\"\n"
        ),
    )?;
    for (id, status) in [
        ("0v2n8dbd", "done"),
        ("0v2n8dbe", "open"),
        ("0v2n8dbf", "active"),
        ("0v2n8dbg", "review"),
    ] {
        std::fs::write(
            issues.join(format!("{id}.md")),
            format!(
                "+++\nid = \"{id}\"\ntitle = \"Load it\"\nkind = \"task\"\n\
                 status = \"{status}\"\nmilestone = \"Beta\"\n\
                 created = 2026-11-25T12:00:00Z\n+++\n"
            ),
        )?;
    }
    Ok(())
}

async fn held_milestones() -> Result<Memory, Box<dyn std::error::Error>> {
    use home::milestone::{Due, State};
    use home_store::MilestoneStore;

    let project = ProjectId::parse(PROJECT).ok_or("project id")?;
    let mut held = Memory::default();
    held.open(project, &titled("Beta", None, State::Open))
        .await?;
    held.open(
        project,
        &titled("Alpha", Due::parse("2026-12-01"), State::Closed),
    )
    .await?;
    Ok(held)
}

async fn scanned(
    scratch: &Scratch,
    store: home_store::Kept,
) -> Result<Vec<Served>, &'static str> {
    let (shown, watched) = watch::channel(None);
    let mut actor = Actor::new(
        Homing {
            host: String::from("Tests"),
            data_dir: scratch.0.clone(),
            remote: Some(String::from("origin")),
            roots: Vec::new(),
            user: None,
            canvases: store,
            connect: |_, _, _| Err(String::from("no tracker")),
            issuers: home::tracker::Issuers::default(),
        },
        shown,
    );
    actor.scan().await;
    let home = watched.borrow().clone().ok_or("no home was shown")?;
    Ok(home
        .projects
        .into_iter()
        .map(|project| Served {
            milestones: project.milestones,
            failure: project.milestones_failure,
        })
        .collect())
}

fn alpha_and_beta() -> Vec<home::milestone::Entry> {
    use home::milestone::{Due, Entry, State, Tally};
    Vec::from([
        Entry {
            milestone: titled("Alpha", Due::parse("2026-12-01"), State::Closed),
            tally: Tally { open: 0, closed: 0 },
        },
        Entry {
            milestone: titled("Beta", None, State::Open),
            tally: Tally { open: 3, closed: 1 },
        },
    ])
}

#[tokio::test]
async fn each_milestone_is_served_in_milestone_order_with_its_issues_counted_from_the_records()
-> Outcome {
    let scratch = Scratch::new()?;
    write_milestone_home(&scratch)?;
    assert_eq!(
        scanned(&scratch, Box::new(held_milestones().await?)).await?,
        [Served {
            milestones: alpha_and_beta(),
            failure: None,
        }]
    );
    Ok(())
}

#[tokio::test]
async fn an_unreachable_tracker_keeps_the_last_milestones_and_serves_its_failure()
-> Outcome {
    let scratch = Scratch::new()?;
    write_milestone_home(&scratch)?;
    scanned(&scratch, Box::new(held_milestones().await?)).await?;
    assert_eq!(
        scanned(&scratch, Box::new(Unreachable(Memory::default()))).await?,
        [Served {
            milestones: alpha_and_beta(),
            failure: Some(String::from("the tracker is unreachable")),
        }]
    );
    Ok(())
}

#[tokio::test]
async fn clone_rejects_invalid_remotes_and_can_clone_a_relative_local_path()
-> Outcome {
    let scratch = Scratch::new()?;
    let root = &scratch.0;
    let dest = root.join("destination");
    for remote in [
        "",
        "   ",
        "--not-a-remote",
        " --not-a-remote",
        "remote\npath",
    ] {
        assert_eq!(
            clone(root, remote, &dest).await,
            Err(String::from("invalid Git remote address"))
        );
        assert!(!dest.exists());
    }
    seed(&root.join("local repo")).await?;
    clone(root, "local repo", &dest).await?;
    assert_eq!(
        text(&dest, &["rev-parse", "HEAD"]).await?,
        text(&root.join("local repo"), &["rev-parse", "HEAD"]).await?,
    );
    Ok(())
}

#[tokio::test]
async fn a_pending_home_commit_stays_with_its_verified_destination() -> Outcome
{
    let scratch = Scratch::new()?;
    let root = &scratch.0;
    let source = root.join("source");
    seed(&source).await?;
    let origin = root.join("origin.git");
    let other = root.join("other.git");
    let source_url = source.to_str().ok_or("invalid source path")?;
    for name in ["origin.git", "other.git"] {
        run(root, &["clone", "--bare", "--", source_url, name]).await?;
    }
    let original_url = origin.to_str().ok_or("invalid origin path")?;
    let other_url = other.to_str().ok_or("invalid other path")?;
    let managed = root.join("home-repo");
    clone(root, original_url, &managed).await?;
    run(&managed, &["remote", "add", "elsewhere", other_url]).await?;
    run(&managed, &["config", "remote.pushDefault", "elsewhere"]).await?;
    add_commit(&managed, "pending").await?;
    let pending = text(&managed, &["rev-parse", "HEAD"]).await?;
    let previous = text(&other, &["rev-parse", "HEAD"]).await?;
    let (shown, _) = watch::channel(None);
    let mut actor = Actor::new(
        Homing {
            host: String::from("Tests"),
            data_dir: root.clone(),
            remote: Some(other_url.to_owned()),
            roots: Vec::new(),
            user: None,
            canvases: Box::new(Memory::default()),
            connect: |_, _, _| Err(String::from("no tracker")),
            issuers: home::tracker::Issuers::default(),
        },
        shown,
    );
    assert!(actor.bring_up(other_url).await.is_err());
    assert_eq!(text(&managed, &["rev-parse", "HEAD"]).await?, pending);
    assert_eq!(text(&origin, &["rev-parse", "HEAD"]).await?, previous);
    let intended =
        Destination::verified(&managed, original_url.to_owned()).await?;
    intended.push(&managed).await?;
    assert_eq!(text(&origin, &["rev-parse", "HEAD"]).await?, pending);
    assert_eq!(text(&other, &["rev-parse", "HEAD"]).await?, previous);
    Ok(())
}

#[tokio::test]
async fn a_present_remote_branch_with_a_failed_tracking_update_blocks_a_start()
-> Outcome {
    let scratch = Scratch::new()?;
    let root = &scratch.0;
    let source = root.join("source");
    let checkout = root.join("checkout");
    seed(&source).await?;
    run(&source, &["branch", "issue/task"]).await?;
    clone(
        root,
        source.to_str().ok_or("invalid source path")?,
        &checkout,
    )
    .await?;
    run(&source, &["branch", "-D", "issue/task"]).await?;
    add_commit(&source, "new issue tip").await?;
    run(&source, &["branch", "issue/task"]).await?;
    let lock = checkout.join(".git/refs/remotes/origin/issue/task.lock");
    std::fs::create_dir_all(lock.parent().ok_or("invalid ref lock path")?)?;
    std::fs::File::create(lock)?;
    assert!(matches!(
        remote_branch(&checkout, "refs/heads/issue/task").await,
        Remote::PresentUnfetched(_)
    ));
    assert_eq!(
        remote_branch(&checkout, "refs/heads/issue/absent").await,
        Remote::Absent
    );
    Ok(())
}

#[test]
fn nested_issue_reads_and_atomic_replacements_use_the_checkout() -> Outcome {
    let scratch = Scratch::new()?;
    let checkout = scratch.0.join("checkout");
    std::fs::create_dir(&checkout)?;
    let path = "projects/alpha/issues/issue.md";
    assert_eq!(super::read_issue(&checkout, path)?, None);
    for contents in ["original", "replayed"] {
        let written = super::write_issue(&checkout, path, contents)?;
        assert_eq!(
            super::read_issue(&checkout, path)?.as_deref(),
            Some(contents)
        );
        drop(written);
    }
    assert_eq!(
        std::fs::read_dir(checkout.join("projects/alpha/issues"))?.count(),
        1
    );
    assert!(
        super::write_issue(&checkout, "new/../outside/issue.md", "edited")
            .is_err()
    );
    assert!(!checkout.join("new").try_exists()?);
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_issue_path_rejects_linked_components_before_creating_directories()
-> Outcome {
    let scratch = Scratch::new()?;
    let checkout = scratch.0.join("checkout");
    let outside = scratch.0.join("outside");
    std::fs::create_dir(&checkout)?;
    std::fs::create_dir(&outside)?;
    let sentinel = outside.join("sentinel");
    std::fs::write(&sentinel, b"unchanged")?;
    std::os::unix::fs::symlink(&outside, checkout.join("projects"))?;
    assert!(
        super::write_issue(&checkout, "projects/new/issue.md", "edited")
            .is_err()
    );
    assert!(!outside.join("new").try_exists()?);
    assert!(super::read_issue(&checkout, "projects/sentinel").is_err());
    let linked_checkout = scratch.0.join("linked-checkout");
    std::os::unix::fs::symlink(&outside, &linked_checkout)?;
    assert!(
        super::write_issue(&linked_checkout, "sentinel", "edited").is_err()
    );
    std::fs::remove_file(checkout.join("projects"))?;
    std::fs::create_dir(checkout.join("projects"))?;
    std::os::unix::fs::symlink(&sentinel, checkout.join("projects/issue.md"))?;
    assert!(
        super::write_issue(&checkout, "projects/issue.md", "edited").is_err()
    );
    assert!(super::read_issue(&checkout, "projects/issue.md").is_err());
    assert_eq!(std::fs::read(sentinel)?, b"unchanged");
    Ok(())
}
