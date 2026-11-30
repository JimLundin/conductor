use std::fs;
use std::path::PathBuf;

use home::canvas::{Block, Canvas, CanvasFile, CanvasKey, CanvasName};
use home::layout;
use home::milestone::{Milestone, State};
use home::{IssueId, ProjectId, UnixMillis};
use home_store::{CanvasStore, MilestoneStore, Plant, StoreError};

use super::FolderStore;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        Self(
            std::env::temp_dir()
                .join(format!("home-files-{name}-{}", std::process::id())),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.0);
    }
}

fn key(name: &str) -> Result<CanvasKey, Box<dyn std::error::Error>> {
    Ok(CanvasKey {
        project: ProjectId::parse("a1b2c3").ok_or("project")?,
        issue: home::tracker::Issuer::MARKDOWN
            .read("0v29xv1q")
            .ok_or("issue")?,
        name: CanvasName::parse(name)?,
    })
}

#[tokio::test]
async fn the_folder_store_keeps_the_store_contract() {
    let scratch = Scratch::new("contract");
    let root = scratch.0.clone();
    assert_eq!(
        home_store::contract(
            &mut FolderStore::new(scratch.0.clone()),
            &[
                IssueId::of(&home::Slug::new(1)),
                IssueId::of(&home::Slug::new(2)),
            ],
            async |_, key| spoiled(&root, key),
            async |_, plant| Some(planted(&root, plant))
        )
        .await,
        Ok(())
    );
}

fn spoiled(root: &std::path::Path, key: &CanvasKey) {
    let folder = root
        .join(layout::issues(&key.project))
        .join(super::segment(&key.issue));
    let made = fs::create_dir_all(&folder).and_then(|()| {
        fs::write(folder.join(format!("{}.json", key.name)), "{}")
    });
    assert!(made.is_ok(), "spoiling {key:?}: {made:?}");
}

fn planted(root: &std::path::Path, plant: &Plant) -> String {
    let (folder, file) = match plant {
        Plant::Folder { project, issue } => (
            format!(
                "{}/{}/notes.json",
                layout::issues(project),
                super::segment(issue)
            ),
            None,
        ),
        Plant::Unnamed { project, issue } => (
            format!("{}/{}", layout::issues(project), super::segment(issue)),
            Some(String::from("Bad Name.json")),
        ),
        Plant::NotAnIssue(project) => {
            (format!("{}/not an issue", layout::issues(project)), None)
        }
    };
    let made = fs::create_dir_all(root.join(&folder)).and_then(|()| {
        file.as_ref().map_or(Ok(()), |named| {
            fs::write(root.join(&folder).join(named), "{}")
        })
    });
    assert!(made.is_ok(), "planting {plant:?} in {folder}: {made:?}");
    file.map_or_else(|| folder.clone(), |named| format!("{folder}/{named}"))
}

#[tokio::test]
async fn a_canvas_is_kept_as_json_in_its_issue_s_folder_by_name_which_put_reports()
-> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new("canvas-path");
    let file = CanvasFile {
        written: UnixMillis(5),
        by: String::from("devbox·claude"),
        canvas: Canvas::new(
            String::from("t"),
            vec![Block::Prose {
                text: String::from("x"),
            }],
        )?,
    };
    let wrote = FolderStore::new(scratch.0.clone())
        .put(&key("design-tree")?, &file)
        .await?;
    assert_eq!(
        wrote.home_file.as_deref(),
        Some("issues/a1b2c3/0v29xv1q/design-tree.json")
    );
    let kept = fs::read_to_string(
        scratch.0.join("issues/a1b2c3/0v29xv1q/design-tree.json"),
    )?;
    assert_eq!(CanvasFile::parse(&kept), Ok(file));
    Ok(())
}

#[test]
fn a_canvas_put_touches_the_home_file_it_will_write_before_writing_it()
-> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new("canvas-touches");
    let store = FolderStore::new(scratch.0.clone());
    assert_eq!(
        store.touches(&key("design-tree")?),
        Vec::from([String::from("issues/a1b2c3/0v29xv1q/design-tree.json")])
    );
    assert!(!scratch.0.exists());
    Ok(())
}

struct Unsafe;

impl std::fmt::Display for Unsafe {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("../42")
    }
}

impl home::TrackerId for Unsafe {
    fn read(text: &str) -> Option<Self> {
        (text == "../42").then_some(Self)
    }
}

#[tokio::test]
async fn an_issue_id_with_path_characters_is_one_canvas_directory()
-> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new("qualified-canvas");
    let mut store = FolderStore::new(scratch.0.clone());
    let mut key = key("plan")?;
    key.issue = IssueId::of(&Unsafe);
    let file = CanvasFile {
        written: UnixMillis(5),
        by: String::from("author"),
        canvas: Canvas::new(
            String::from("Plan"),
            vec![Block::Prose {
                text: String::from("text"),
            }],
        )?,
    };
    store.put(&key, &file).await?;
    assert!(
        scratch
            .0
            .join("issues/a1b2c3/%2E%2E%2F42/plan.json")
            .is_file()
    );
    assert_eq!(store.get(&key)?, Some(file));
    Ok(())
}

#[test]
fn a_kept_file_that_isnt_a_canvas_is_refused_as_invalid_under_its_key()
-> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new("canvas-invalid");
    let folder = scratch.0.join("issues/a1b2c3/0v29xv1q");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("design.json"), "{}")?;
    let store = FolderStore::new(scratch.0.clone());
    assert!(matches!(
        store.get(&key("design")?),
        Err(StoreError::Invalid { key: at, .. }) if at == key("design")?
    ));
    assert_eq!(store.all()?.canvases, [key("design")?]);
    Ok(())
}

#[test]
fn a_folder_the_store_cant_read_is_unavailable_not_empty()
-> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new("canvas-unreadable");
    fs::create_dir_all(&scratch.0)?;
    fs::write(scratch.0.join("issues"), "not a folder")?;
    let store = FolderStore::new(scratch.0.clone());
    let key = key("design")?;
    assert!(matches!(
        store.list(&key.project, &key.issue),
        Err(StoreError::Unavailable { .. })
    ));
    assert!(matches!(store.all(), Err(StoreError::Unavailable { .. })));
    Ok(())
}

#[tokio::test]
async fn an_opened_milestone_gets_a_fresh_slug_that_names_its_file()
-> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new("milestone-open");
    let mut store = FolderStore::new(scratch.0.clone());
    let project = ProjectId::parse("a1b2c3").ok_or("project")?;
    let beta = Milestone {
        title: String::from("Beta"),
        due: None,
        state: State::Open,
        description: String::new(),
    };
    let first = store.open(project, &beta).await?;
    let second = store.open(project, &beta).await?;
    let mut held: Vec<String> = store
        .milestones(project)
        .await?
        .into_iter()
        .map(|record| record.key)
        .collect();
    held.sort();
    let mut opened = Vec::from([first.key.clone(), second.key.clone()]);
    opened.sort();
    assert_ne!(first.key, second.key);
    assert_eq!(held, opened);
    assert!(
        store
            .touches_milestone(project, &first.key)
            .first()
            .is_some_and(|place| scratch.0.join(place).is_file())
    );
    Ok(())
}
