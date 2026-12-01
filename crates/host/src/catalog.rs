use alloc::{format, string::String};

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

#[must_use]
pub fn is_legacy(remote: &str) -> bool {
    matches_repository(remote, "JimLundin/home")
}

#[must_use]
pub fn is_catalog(remote: &str) -> bool {
    matches_repository(remote, "JimLundin/catalog")
}

#[must_use]
pub fn retarget(remote: String) -> String {
    if let Some((prefix, project, suffix)) = github_path(&remote)
        && project.eq_ignore_ascii_case("JimLundin/home")
    {
        return format!("{prefix}JimLundin/catalog{suffix}");
    }
    remote
}

#[must_use]
pub fn same_catalog(left: &str, right: &str) -> bool {
    is_catalog(left) && is_catalog(right)
}

pub fn push_retarget(
    configured: Option<String>,
) -> Result<Option<String>, String> {
    match configured {
        Some(url) if is_legacy(&url) => Ok(Some(retarget(url))),
        Some(url) if !is_catalog(&url) => Err(String::from(
            "the old home checkout has a different origin push URL",
        )),
        _ => Ok(None),
    }
}
