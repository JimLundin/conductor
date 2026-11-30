use std::path::Path;
use std::sync::Arc;

use home::backend::{Backend, Capability, CredentialState, Refusal, Selection};
use project_runtime::{Registration, Registry, VersionControl};

use crate::{ADAPTER, GitWorkspaces};

#[must_use]
pub fn local(data: &Path) -> Arc<dyn VersionControl> {
    Arc::new(GitWorkspaces::new(data.join("worktrees")))
}

fn checkout(
    selection: &Selection,
    directory: &Path,
) -> Result<git2::Repository, Refusal> {
    let invalid = || Refusal::InvalidConfiguration {
        backend: Backend::VersionControl,
    };
    let selected = Path::new(&selection.resource);
    selected.is_absolute().then_some(()).ok_or_else(invalid)?;
    selection
        .options
        .trim()
        .is_empty()
        .then_some(())
        .ok_or_else(invalid)?;
    let canonical = selected.canonicalize().map_err(|_| invalid())?;
    let repo = git2::Repository::discover(directory).map_err(|_| invalid())?;
    let observed = repo.workdir().and_then(|root| root.canonicalize().ok());
    if observed.as_deref() != Some(&canonical) {
        return Err(invalid());
    }
    Ok(repo)
}

pub fn register(
    registry: &mut Registry,
    adapter: Arc<dyn VersionControl>,
    selection: &Selection,
    directory: &Path,
) -> Result<(), Refusal> {
    if selection.adapter != ADAPTER {
        return Ok(());
    }
    let repo = checkout(selection, directory)?;
    let usable = repo
        .head()
        .and_then(|head| head.peel_to_commit())
        .is_ok_and(|commit| crate::features::check(&repo, commit.id()).is_ok());
    registry.register_version_control(
        Registration {
            selection: selection.clone(),
            credential: selection
                .credential
                .as_ref()
                .map_or(CredentialState::NotRequired, |_| {
                    CredentialState::Missing
                }),
            capabilities: if usable {
                vec![
                    Capability::PrepareWorkspace,
                    Capability::CaptureSnapshot,
                    Capability::InstallSnapshot,
                    Capability::CompareSnapshots,
                    Capability::PreserveWorkspace,
                ]
            } else {
                Vec::new()
            },
        },
        adapter,
    )
}

#[cfg(test)]
mod tests;
