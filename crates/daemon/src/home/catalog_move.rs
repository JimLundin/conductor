use std::path::Path;

use super::{
    Destination, ancestor, commit_of, remote_failure, run, text,
    verify_checkout_path,
};

const BACKUPS: &str = "refs/conductor/catalog-move-backup";

fn github_path(remote: &str) -> Option<(&str, &str, &str)> {
    let (scheme, authority, path) =
        if let Some((scheme, address)) = remote.split_once("://") {
            let (authority, path) = address.split_once('/')?;
            (scheme, authority, path)
        } else {
            let (authority, path) = remote.split_once(':')?;
            ("ssh", authority, path)
        };
    if authority.contains(['/', '\\'])
        || authority.chars().any(char::is_whitespace)
    {
        return None;
    }
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let lower_host = host.to_ascii_lowercase();
    let github = match scheme {
        "https" => {
            matches!(lower_host.as_str(), "github.com" | "github.com:443")
        }
        "ssh" => matches!(
            lower_host.as_str(),
            "github.com" | "github.com:22" | "ssh.github.com:443"
        ),
        _ => false,
    };
    let original = path.trim_end_matches('/');
    let (repository, suffix) = original
        .rsplit_once('.')
        .filter(|(_, suffix)| suffix.eq_ignore_ascii_case("git"))
        .map_or((original, ""), |(repository, _)| (repository, ".git"));
    github.then_some((&remote[..remote.len() - path.len()], repository, suffix))
}

fn matches_repository(remote: &str, repository: &str) -> bool {
    github_path(remote)
        .is_some_and(|(_, path, _)| path.eq_ignore_ascii_case(repository))
}

fn legacy(remote: &str) -> bool {
    matches_repository(remote, "JimLundin/home")
}

fn catalog(remote: &str) -> bool {
    matches_repository(remote, "JimLundin/catalog")
}

pub(super) fn retarget(remote: String) -> String {
    if let Some((prefix, project, suffix)) = github_path(&remote)
        && project.eq_ignore_ascii_case("JimLundin/home")
    {
        return format!("{prefix}JimLundin/catalog{suffix}");
    }
    remote
}

pub(super) fn same_catalog(left: &str, right: &str) -> bool {
    catalog(left) && catalog(right)
}

pub(super) async fn git(
    path: &Path,
    remote: &str,
    args: &[&str],
) -> Result<(), String> {
    if !catalog(remote) {
        return run(path, args).await;
    }
    let expanded = if args.first() == Some(&"push") {
        push_url(path, remote).await?
    } else {
        fetch_url(path, remote).await?
    };
    let scoped = format!("http.{expanded}.followRedirects=false");
    let mut guarded = vec!["-c", "http.followRedirects=false"];
    if expanded.starts_with("https://") {
        guarded.extend(["-c", &scoped]);
    }
    guarded.extend_from_slice(args);
    run(path, &guarded)
        .await
        .map_err(|reason| remote_failure(&expanded, &reason))
}

async fn fetch_url(path: &Path, remote: &str) -> Result<String, String> {
    let expanded = text(path, &["ls-remote", "--get-url", "--", remote])
        .await
        .map_err(|_| String::from("could not resolve the catalog fetch URL"))?;
    verify_catalog(expanded)
}

async fn push_url(path: &Path, remote: &str) -> Result<String, String> {
    let name = format!("conductor-catalog-{}", ulid::Ulid::new());
    let url = format!("remote.{name}.url={remote}");
    let listed = text(path, &["-c", &url, "remote", "--verbose"])
        .await
        .map_err(|_| String::from("could not resolve the catalog push URL"))?;
    let prefix = format!("{name}\t");
    let mut pushes = listed
        .lines()
        .filter_map(|line| line.strip_prefix(&prefix)?.strip_suffix(" (push)"));
    match (pushes.next(), pushes.next()) {
        (Some(expanded), None) => verify_catalog(expanded.to_owned()),
        _ => Err(String::from("could not resolve the catalog push URL")),
    }
}

fn verify_catalog(expanded: String) -> Result<String, String> {
    if catalog(&expanded) {
        Ok(expanded)
    } else {
        Err(String::from(
            "Git rewrites the catalog URL to a different repository",
        ))
    }
}

pub(super) async fn move_origin(
    clone: &Path,
    remote: &str,
) -> Result<(), String> {
    if !catalog(remote) {
        return Ok(());
    }
    verify_checkout_path(clone).await?;
    let origin = text(clone, &["config", "--get-all", "remote.origin.url"])
        .await
        .map_err(|_| {
            String::from("the existing home checkout has no origin")
        })?;
    if !legacy(&origin) {
        return Ok(());
    }
    let destination =
        Destination::for_checkout(clone, remote.to_owned()).await?;
    push_url(clone, remote).await?;
    let configured_push =
        text(clone, &["config", "--get-all", "remote.origin.pushurl"])
            .await
            .ok();
    if configured_push
        .as_deref()
        .is_some_and(|url| !legacy(url) && !catalog(url))
    {
        return Err(String::from(
            "the old home checkout has a different origin push URL",
        ));
    }
    check_history(clone, &destination).await?;
    if let Some(push_url) = configured_push.filter(|url| legacy(url)) {
        let moved = retarget(push_url);
        run(clone, &["remote", "set-url", "--push", "origin", &moved]).await?;
    }
    run(clone, &["remote", "set-url", "origin", remote]).await
}

async fn check_history(
    clone: &Path,
    destination: &Destination,
) -> Result<(), String> {
    let tracked =
        commit_of(clone, &destination.tracking)
            .await
            .ok_or_else(|| {
                String::from("the old home checkout has no origin commit")
            })?;
    git(
        clone,
        &destination.remote,
        &[
            "fetch",
            "--quiet",
            "--no-tags",
            "--refmap=",
            "--",
            &destination.remote,
            &destination.branch,
        ],
    )
    .await
    .map_err(|reason| remote_failure(&destination.remote, &reason))?;
    let incoming = commit_of(clone, "FETCH_HEAD").await;
    if !ancestor(clone, Some(&tracked), incoming.as_deref()).await {
        return Err(String::from(
            "catalog does not contain the old home checkout's origin commit",
        ));
    }
    let dirty = text(clone, &["status", "--porcelain"])
        .await
        .map_err(|error| error.to_string())?;
    if !dirty.is_empty() {
        return Err(String::from(
            "save the old home checkout's uncommitted changes before moving to catalog",
        ));
    }
    let local = commit_of(clone, "HEAD").await.ok_or_else(|| {
        String::from("the old home checkout has no local commit")
    })?;
    if !ancestor(clone, Some(&local), incoming.as_deref()).await {
        let backup = format!("{BACKUPS}/{local}");
        run(clone, &["update-ref", &backup, &local]).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
