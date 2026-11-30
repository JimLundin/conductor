use super::*;

#[tokio::test]
async fn an_owner_record_is_kept_before_the_branch_exists() -> Result<(), String>
{
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let issue = home::tracker::Issuer::MARKDOWN
        .read("0rest042")
        .ok_or_else(|| String::from("fixture identity"))?;
    let mut held = lock(directory.path()).await?;
    held.reserve(&issue, "refs/heads/kept", false)?;
    drop(held);
    let mut reopened = lock(directory.path()).await?;
    reopened.reserve(&issue, "refs/heads/kept", true)?;
    let other = home::tracker::Issuer::MARKDOWN
        .read("0rest043")
        .ok_or_else(|| String::from("fixture identity"))?;
    assert!(reopened.reserve(&other, "refs/heads/kept", true).is_err());
    assert!(
        reopened
            .reserve(&issue, "refs/heads/renamed", false)
            .is_err()
    );
    assert_eq!(
        read(&directory.path().join("conductor-issue-owners.state"))?.len(),
        1
    );
    Ok(())
}
