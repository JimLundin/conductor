use super::{Registry, describe};

fn configuration(options: &str) -> home::flow::snapshot::Snapshot {
    configuration_with_flow(
        options,
        home::flow::load(include_str!("../../../home/src/flow/test-flow.toml")),
    )
}

fn configuration_with_flow(
    options: &str,
    flow: Result<home::flow::Flow, String>,
) -> home::flow::snapshot::Snapshot {
    let project = format!(
        "name = \"local\"\ntitle = \"Local\"\nroot = \"fc27e50efb661d7ef4a45d3edbe0234ff0a6fbd5\"\n{options}"
    );
    home::flow::snapshot::Snapshot::of(home::flow::snapshot::Inputs {
        flow,
        projects: home::project::Listing {
            projects: home::project::read("a1b2c3", &project)
                .into_iter()
                .collect(),
            ..home::project::Listing::default()
        },
        issues: Vec::new(),
        unread: Vec::new(),
        issuers: adapters::ISSUERS,
    })
}

#[test]
fn project_board_sets_up_the_trackers_board_with_the_hosts_credentials()
-> std::io::Result<()> {
    let scratch = std::env::temp_dir()
        .join(format!("home-cli-board-{}", std::process::id()));
    let data = scratch.join("data");
    std::fs::create_dir_all(&data)?;
    std::fs::write(
        scratch.join("home.toml"),
        format!(
            "{}\n[projects.a1b2c3]\nname = \"local\"\ntitle = \"Local\"\nroot = \"fc27e50efb661d7ef4a45d3edbe0234ff0a6fbd5\"\n[projects.a1b2c3.backends.tracker]\nadapter = \"github\"\nresource = \"owner/issues\"\ncredential = \"host/issues\"\n",
            include_str!("../../../home/src/flow/test-flow.toml")
        ),
    )?;
    let args = ["project", "board", "local"]
        .into_iter()
        .map(String::from)
        .chain([data.to_string_lossy().into_owned()])
        .collect::<Vec<_>>();
    let answered = super::answer(&scratch, &args);
    std::fs::remove_dir_all(&scratch)?;
    assert_eq!(
        answered,
        Some((
            String::from("home: issues: host credential is missing\n"),
            1
        ))
    );
    Ok(())
}

#[test]
fn a_configured_tracker_reports_its_missing_credential() -> Result<(), String> {
    let loaded = configuration(
        "[backends.tracker]\nadapter = \"github\"\nresource = \"owner/issues\"\nboard = \"PVT_issues\"\n",
    );
    let report = describe(
        std::path::Path::new("."),
        &loaded,
        "local",
        &mut Registry::default(),
        std::path::Path::new("."),
    )?;
    assert!(
        report.contains("read issues: host credential is missing"),
        "{report}"
    );
    assert!(
        report.contains("capture snapshot: version control not configured"),
        "{report}"
    );
    Ok(())
}

#[test]
fn invalid_provider_options_refuse_the_configuration_query() {
    let loaded = configuration(
        "[backends.tracker]\nadapter = \"github\"\nresource = \"owner/issues\"\noptions = 'namespace = \"\"'\n",
    );
    assert!(
        describe(
            std::path::Path::new("."),
            &loaded,
            "local",
            &mut Registry::default(),
            std::path::Path::new(".")
        )
        .is_err()
    );
}

#[test]
fn local_and_hosting_capabilities_do_not_require_issue_flow()
-> Result<(), String> {
    let loaded = configuration_with_flow(
        "[backends.version_control]\nadapter = \"local-vcs\"\nresource = \"/local/project\"\n[backends.hosting]\nadapter = \"github\"\nresource = \"owner/builds\"\noptions = 'queue = \"configured\"'\n",
        Err(String::from("issue flow is unavailable")),
    );
    let report = describe(
        std::path::Path::new("."),
        &loaded,
        "local",
        &mut Registry::default(),
        std::path::Path::new("."),
    )?;
    assert!(
        report
            .contains("capture snapshot: adapter \"local-vcs\" is unavailable"),
        "{report}"
    );
    assert!(
        report.contains("read statuses: adapter \"github\" is unavailable"),
        "{report}"
    );
    assert!(
        report.contains("read issues: tracker not configured"),
        "{report}"
    );
    Ok(())
}

#[test]
fn hosting_options_are_not_parsed_as_issue_mapping_options()
-> Result<(), String> {
    let loaded = configuration(
        "[backends.hosting]\nadapter = \"github\"\nresource = \"owner/builds\"\noptions = 'queue = \"configured\"'\n",
    );
    let report = describe(
        std::path::Path::new("."),
        &loaded,
        "local",
        &mut Registry::default(),
        std::path::Path::new("."),
    )?;
    assert!(
        report.contains("read statuses: adapter \"github\" is unavailable"),
        "{report}"
    );
    Ok(())
}
