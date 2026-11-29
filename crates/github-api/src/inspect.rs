use std::path::Path;

use github::access::{AccessError, Observation, Read};
use home::backend::{Backend, Backends};
use octocrab::models::Repository;
use octocrab::params::repos::Commitish;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};

use crate::client::classify;
use crate::{Client, FleetResolver, HostCredentials};

const PATH_SEGMENT: &AsciiSet = &CONTROLS
    .add(b'/')
    .add(b'%')
    .add(b'?')
    .add(b'#')
    .add(b' ')
    .add(b'\\');

impl Client {
    pub(crate) async fn metadata(&self) -> Result<Repository, AccessError> {
        let metadata = self
            .reader
            .repos(self.repository.owner(), self.repository.name())
            .get()
            .await
            .map_err(classify)?;
        if !metadata
            .full_name
            .as_deref()
            .is_some_and(|name| self.repository.matches(name))
        {
            return Err(AccessError::RepositoryUnavailable);
        }
        Ok(metadata)
    }

    pub async fn inspect(&self, backend: Backend) -> Vec<Observation> {
        let metadata = self.metadata().await;
        let mut observations = Vec::new();
        for read in Read::for_backend(backend) {
            let result = match &metadata {
                Ok(repo) => self.probe(repo, *read).await,
                Err(error) => Err(*error),
            };
            observations.push(Observation {
                read: *read,
                result,
            });
        }
        observations
    }

    async fn probe(
        &self,
        repo: &Repository,
        read: Read,
    ) -> Result<(), AccessError> {
        let owner = self.repository.owner();
        let name = self.repository.name();
        match read {
            Read::Issues => self
                .reader
                .issues(owner, name)
                .list()
                .per_page(1u8)
                .send()
                .await
                .map(drop)
                .map_err(classify),
            Read::Workflows => self
                .reader
                .workflows(owner, name)
                .list_all_runs()
                .per_page(1u8)
                .send()
                .await
                .map(drop)
                .map_err(classify),
            Read::Statuses => self
                .reader
                .repos(owner, name)
                .list_statuses(default_branch(repo)?)
                .per_page(1u8)
                .send()
                .await
                .map(drop)
                .map_err(classify),
            Read::Checks => self.checks(repo).await,
        }
    }

    async fn checks(&self, repo: &Repository) -> Result<(), AccessError> {
        if !self.kind.permits_checks(repo.private) {
            return Err(AccessError::PermissionDenied);
        }
        self.reader
            .checks(self.repository.owner(), self.repository.name())
            .list_check_runs_for_git_ref(Commitish(default_branch(repo)?))
            .per_page(1u8)
            .send()
            .await
            .map(drop)
            .map_err(classify)
    }
}

fn default_branch(repo: &Repository) -> Result<String, AccessError> {
    let branch = repo
        .default_branch
        .as_deref()
        .ok_or(AccessError::RepositoryUnavailable)?;
    Ok(utf8_percent_encode(branch, PATH_SEGMENT).to_string())
}

pub async fn access(data: &Path, backends: &Backends) -> Vec<Observation> {
    observations(&HostCredentials::new(data), backends).await
}

async fn observations(
    credentials: &HostCredentials,
    backends: &Backends,
) -> Vec<Observation> {
    observations_at(credentials, backends, github::mapping::AUTHORITY).await
}

async fn observations_at(
    credentials: &HostCredentials,
    backends: &Backends,
    endpoint: &str,
) -> Vec<Observation> {
    let mut found = Vec::new();
    for backend in [Backend::IssueTracker, Backend::RepositoryHosting] {
        if let Some(selection) = backends
            .selected(backend)
            .filter(|selection| selection.adapter == github::ADAPTER)
        {
            found.extend(
                inspect_selection(credentials, backend, selection, endpoint)
                    .await,
            );
        }
    }
    found
}

pub async fn project_access(
    catalog: &Path,
    project: &str,
    data: &Path,
) -> Result<(String, u8), String> {
    inspect_project(
        catalog,
        project,
        &HostCredentials::new(data),
        github::mapping::AUTHORITY,
    )
    .await
}

pub async fn project_access_with_fleet(
    catalog: &Path,
    project: &str,
    data: &Path,
    resolver: FleetResolver,
) -> Result<(String, u8), String> {
    inspect_project(
        catalog,
        project,
        &HostCredentials::with_fleet(data, resolver),
        github::mapping::AUTHORITY,
    )
    .await
}

pub async fn inspect_project(
    catalog: &Path,
    project: &str,
    credentials: &HostCredentials,
    endpoint: &str,
) -> Result<(String, u8), String> {
    let configuration = home_files::configuration(
        catalog,
        home::tracker::Issuers::new(&[github::ISSUER]),
    );
    let selected = github::configuration::selected(&configuration, project)?;
    let observed =
        observations_at(credentials, &selected.project.backends, endpoint)
            .await;
    let mut failed = observed.iter().any(|read| read.result.is_err());
    let mut report = github::access::report(&observed);
    if let Some(tracker) = &selected.tracker {
        let (line, refused) = crate::board::access_line(
            credentials,
            &selected.project.name,
            tracker.selection,
            endpoint,
        )
        .await;
        report.push_str(&line);
        failed |= refused;
        if tracker.selection.board.is_some() {
            let (line, refused) =
                types_line(credentials, tracker, endpoint).await;
            report.push_str(&line);
            failed |= refused;
        }
    }
    Ok((report, u8::from(failed)))
}

async fn types_line(
    credentials: &HostCredentials,
    tracker: &github::configuration::TrackerMapping<'_>,
    endpoint: &str,
) -> (String, bool) {
    let listed = match credentials.connect_at(tracker.selection, endpoint) {
        Ok(client) => client.issue_types().await,
        Err(error) => Err(error),
    };
    match listed {
        Ok(types) => (github::board::types_report(tracker.flow, &types), false),
        Err(error) => (format!("issue types: {error}\n"), true),
    }
}

async fn inspect_selection(
    credentials: &HostCredentials,
    backend: Backend,
    selection: &home::backend::Selection,
    endpoint: &str,
) -> Vec<Observation> {
    match credentials.connect_at(selection, endpoint) {
        Ok(client) => client.inspect(backend).await,
        Err(error) => Read::for_backend(backend)
            .iter()
            .map(|read| Observation {
                read: *read,
                result: Err(error),
            })
            .collect(),
    }
}
