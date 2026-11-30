use clap::Parser as _;

use super::Args;

#[test]
fn an_unknown_provider_is_refused_naming_the_ones_the_host_has() {
    let refusal =
        r#"no provider is called "gemini"; the providers are claude, codex"#;
    for given in [
        ["orchestrator", "host", "--cli", "gemini=/opt/gemini"],
        ["orchestrator", "host", "--model", "gemini=pro"],
        ["orchestrator", "login", "gemini", "--account=me"],
    ] {
        assert!(
            Args::try_parse_from(given)
                .is_err_and(|error| error.to_string().contains(refusal)),
            "{given:?}"
        );
    }
    assert!(
        Args::try_parse_from(["orchestrator", "host", "--cli", "codex=/x"])
            .is_ok()
    );
}

#[test]
fn fleet_commands_exclude_release_management() {
    assert!(Args::try_parse_from(["orchestrator", "fleet", "status"]).is_ok());
    assert!(
        Args::try_parse_from(["orchestrator", "fleet", "revision"]).is_err()
    );
    assert!(
        Args::try_parse_from([
            "orchestrator",
            "fleet",
            "publish",
            "release.json"
        ])
        .is_err()
    );
}
