use super::{ADAPTER, local, register};
use home::backend::{Backend, Backends, Capability, Refusal, Selection};
use project_runtime::Registry;

#[test]
fn local_capabilities_apply_only_to_the_selected_checkout() -> anyhow::Result<()>
{
    let selected = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let repo = git2::Repository::init(selected.path())?;
    let signature = git2::Signature::now("Fixture", "fixture@example.test")?;
    let tree = repo.find_tree(repo.index()?.write_tree()?)?;
    repo.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])?;
    git2::Repository::init(other.path())?;
    let subdirectory = selected.path().join("src");
    std::fs::create_dir(&subdirectory)?;
    let mut registry = Registry::default();
    let selection = Selection {
        adapter: String::from(ADAPTER),
        resource: selected.path().display().to_string(),
        options: String::new(),
        credential: Some(
            String::from("network")
                .try_into()
                .map_err(anyhow::Error::msg)?,
        ),
        board: None,
    };
    assert_eq!(
        register(&mut registry, local(data.path()), &selection, other.path()),
        Err(Refusal::InvalidConfiguration {
            backend: Backend::VersionControl
        })
    );
    assert_eq!(
        register(&mut registry, local(data.path()), &selection, &subdirectory),
        Ok(())
    );
    let project = Backends {
        version_control: Some(selection.clone()),
        ..Backends::default()
    };
    assert_eq!(
        registry.preflight(&project, Capability::PrepareWorkspace),
        Ok(())
    );
    assert_eq!(
        registry.preflight(&project, Capability::InstallSnapshot),
        Ok(())
    );
    assert_eq!(
        registry.preflight(&project, Capability::IntegrateSession),
        Err(Refusal::CapabilityUnavailable {
            capability: Capability::IntegrateSession
        })
    );
    repo.config()?.set_bool("remote.origin.promisor", true)?;
    let mut unsupported = Registry::default();
    assert_eq!(
        register(
            &mut unsupported,
            local(data.path()),
            &selection,
            &subdirectory
        ),
        Ok(())
    );
    assert_eq!(
        unsupported.preflight(&project, Capability::PrepareWorkspace),
        Err(Refusal::CapabilityUnavailable {
            capability: Capability::PrepareWorkspace
        })
    );
    Ok(())
}
