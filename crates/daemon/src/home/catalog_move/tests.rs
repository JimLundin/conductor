use super::{
    BACKUPS, check_history, fetch_url, push_url, retarget, same_catalog,
};
use crate::home::{Destination, clone, commit_of, run};
use std::path::{Path, PathBuf};

type Outcome = Result<(), Box<dyn std::error::Error>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir()
            .join(format!("conductor-catalog-move-{}", ulid::Ulid::new()));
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

const LEGACY: &str = "https://github.com/JimLundin/home.git";
const CATALOG: &str = "https://github.com/JimLundin/catalog.git";

#[test]
fn the_old_github_address_moves_without_changing_the_transport() {
    for (old, new) in [
        (LEGACY, CATALOG),
        (
            "https://github.com/jimlundin/Home",
            "https://github.com/JimLundin/catalog",
        ),
        (
            "git@github.com:JimLundin/home.git",
            "git@github.com:JimLundin/catalog.git",
        ),
        (
            "ssh://git@github.com/JimLundin/home",
            "ssh://git@github.com/JimLundin/catalog",
        ),
    ] {
        assert_eq!(retarget(old.to_owned()), new);
        assert!(same_catalog(new, CATALOG));
    }
    for other in [
        "/tmp/project@github.com:JimLundin/home.git",
        "https://github.com/Other/home.git",
        "https://example.com/JimLundin/home",
        "https://github.com.example.com/JimLundin/home",
        "https://github.com/JimLundin/home-tools",
        "/JimLundin/home.git",
        "home.git",
    ] {
        assert_eq!(retarget(other.to_owned()), other);
    }
}

#[tokio::test]
async fn the_catalog_url_cannot_be_rewritten_to_the_public_home_repository()
-> Outcome {
    let scratch = Scratch::new()?;
    seed(&scratch.0.join("checkout")).await?;
    let checkout = scratch.0.join("checkout");
    fetch_url(&checkout, CATALOG).await?;
    push_url(&checkout, CATALOG).await?;
    run(
        &checkout,
        &["config", &format!("url.{LEGACY}.pushInsteadOf"), CATALOG],
    )
    .await?;
    assert!(push_url(&checkout, CATALOG).await.is_err());
    assert!(fetch_url(&checkout, CATALOG).await.is_ok());
    run(
        &checkout,
        &["config", &format!("url.{LEGACY}.insteadOf"), CATALOG],
    )
    .await?;
    assert!(fetch_url(&checkout, CATALOG).await.is_err());
    Ok(())
}

#[tokio::test]
async fn checking_the_catalog_preserves_local_work_and_rejects_an_unrelated_history()
-> Outcome {
    let scratch = Scratch::new()?;
    let origin = scratch.0.join("old");
    let catalog = scratch.0.join("catalog");
    let checkout = scratch.0.join("checkout");
    seed(&origin).await?;
    seed(&catalog).await?;
    add_commit(&origin, "old catalog history").await?;
    clone(&scratch.0, "old", &checkout).await?;
    add_commit(&checkout, "local work").await?;
    let head = commit_of(&checkout, "HEAD").await.ok_or("missing HEAD")?;
    let destination = Destination::for_checkout(
        &checkout,
        catalog.to_str().ok_or("invalid path")?.to_owned(),
    )
    .await?;
    assert!(check_history(&checkout, &destination).await.is_err());
    clone(&scratch.0, "old", &scratch.0.join("moved")).await?;
    let mut destination = destination;
    destination.remote = scratch
        .0
        .join("moved")
        .to_str()
        .ok_or("invalid path")?
        .to_owned();
    std::fs::write(checkout.join("local"), "untracked work")?;
    assert!(check_history(&checkout, &destination).await.is_err());
    assert_eq!(
        std::fs::read_to_string(checkout.join("local"))?,
        "untracked work"
    );
    std::fs::remove_file(checkout.join("local"))?;
    check_history(&checkout, &destination).await?;
    check_history(&checkout, &destination).await?;
    assert_eq!(
        commit_of(&checkout, "HEAD").await.as_deref(),
        Some(head.as_str())
    );
    assert_eq!(
        commit_of(&checkout, &format!("{BACKUPS}/{head}")).await,
        Some(head)
    );
    Ok(())
}

#[test]
fn a_saved_home_retargets_the_configuration_and_pending_edits_together()
-> Outcome {
    use crate::home::{Actor, Homing, save};
    use home::Stored;
    use home_store::Memory;
    use tokio::sync::watch;

    let scratch = Scratch::new()?;
    let stored = Stored {
        remote: Some(LEGACY.to_owned()),
        ..Stored::default()
    };
    save(
        &scratch.0.join("home.state"),
        &[],
        &stored,
        "test home state",
    )?;
    let actor = |remote: Option<String>| {
        Actor::new(
            Homing {
                host: String::from("Tests"),
                data_dir: scratch.0.clone(),
                remote,
                roots: Vec::new(),
                user: None,
                canvases: Box::new(Memory::default()),
                connect: |_, _, _| Err(String::from("no tracker")),
                issuers: home::tracker::Issuers::default(),
            },
            watch::channel(None).0,
        )
    };
    let saved = actor(None);
    assert_eq!(saved.remote.as_deref(), Some(CATALOG));
    assert_eq!(saved.previous_remote.as_deref(), Some(CATALOG));
    let other = "https://github.com/Other/home.git";
    let given = actor(Some(other.to_owned()));
    assert_eq!(given.remote.as_deref(), Some(other));
    assert_eq!(given.previous_remote.as_deref(), Some(CATALOG));
    Ok(())
}
