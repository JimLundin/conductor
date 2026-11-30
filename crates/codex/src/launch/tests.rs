use agents::{HomeKind, Invocation, Var};

use super::{Edit, app_server, cli, config_edits, login, profile, version};
use crate::CodexCredential;

#[test]
fn the_profile_runs_codex_in_its_private_home() {
    let profile = profile();
    let private = cli(HomeKind::Private).env;
    assert_eq!(
        (
            profile.provider,
            profile.config.file.as_str(),
            [profile.version, profile.status, profile.sign_in.run]
        ),
        (
            crate::PROVIDER,
            "config.toml",
            [
                Invocation::of(private.clone(), &["--version"]),
                Invocation::of(private.clone(), &["login", "status"]),
                Invocation::of(private, &["login", "--device-auth"]),
            ]
        )
    );
}

fn provider() -> CodexCredential {
    CodexCredential::Provider {
        name: String::from("Gateway"),
        base_url: String::from("https://gateway.example/v1"),
        key: String::from("sk-1"),
        model: String::from("gpt-6"),
    }
}

fn path(keys: &[&str]) -> Vec<String> {
    keys.iter().copied().map(String::from).collect()
}

#[test]
fn a_private_home_replaces_codex_home_and_the_key_is_in_the_environment() {
    assert_eq!(
        (
            app_server(HomeKind::Private, Some(&provider())),
            app_server(HomeKind::User, None),
            login(HomeKind::User).args,
        ),
        (
            Invocation {
                env: Vec::from([
                    Var::remove("CODEX_HOME"),
                    Var::remove("CONDUCTOR_CODEX_KEY"),
                    Var::remove("OPENAI_API_KEY"),
                    Var::remove("CODEX_API_KEY"),
                    Var::remove("OPENAI_BASE_URL"),
                    Var::Home(String::from("CODEX_HOME")),
                    Var::set("CONDUCTOR_CODEX_KEY", "sk-1"),
                ]),
                args: path(&[
                    "-c",
                    "analytics.enabled=false",
                    "app-server",
                    "--listen",
                    "stdio://"
                ]),
            },
            Invocation {
                env: Vec::new(),
                args: path(&[
                    "-c",
                    "analytics.enabled=false",
                    "app-server",
                    "--listen",
                    "stdio://"
                ]),
            },
            path(&["login", "--device-auth"]),
        )
    );
}

#[test]
fn a_direct_key_uses_the_filtered_provider_environment() {
    let credential = CodexCredential::ApiKey {
        key: String::from("synthetic-api-key"),
    };
    let invocation = app_server(HomeKind::Private, Some(&credential));
    assert_eq!(
        invocation.env.last(),
        Some(&Var::set("CONDUCTOR_CODEX_KEY", "synthetic-api-key"))
    );
    assert!(
        invocation
            .args
            .iter()
            .all(|arg| !arg.contains("synthetic-api-key"))
    );
    assert_eq!(crate::default_model(&credential), None);
}

#[test]
fn the_version_is_the_first_segments_after_its_slash() {
    assert_eq!(
        [
            version("conductor/0.166.0 (Ubuntu 24.4.0; x86_64)"),
            version("conductor"),
            version(""),
        ],
        [Some("0.166.0"), None, None]
    );
}

#[test]
fn the_provider_goes_in_without_its_key_and_comes_out_with_its_filter() {
    let set = config_edits(Some(&provider()));
    let unset = config_edits(None);
    assert_eq!(
        (&set[2..], &unset[2..]),
        (
            &[
                Edit::Table {
                    path: path(&["model_providers", "conductor"]),
                    entries: [
                        ("name", "Gateway"),
                        ("base_url", "https://gateway.example/v1"),
                        ("env_key", "CONDUCTOR_CODEX_KEY"),
                        ("wire_api", "responses"),
                    ]
                    .map(|(key, value)| {
                        (String::from(key), String::from(value))
                    })
                    .into(),
                },
                Edit::Set {
                    path: path(&[
                        "shell_environment_policy",
                        "filters",
                        "CONDUCTOR_CODEX_KEY"
                    ]),
                    value: String::from("exclude"),
                },
                Edit::Set {
                    path: path(&["model_provider"]),
                    value: String::from("conductor"),
                },
                Edit::Set {
                    path: path(&["model"]),
                    value: String::from("gpt-6"),
                },
            ][..],
            &[
                Edit::Remove(path(&["model_providers", "conductor"])),
                Edit::Remove(path(&[
                    "shell_environment_policy",
                    "filters",
                    "CONDUCTOR_CODEX_KEY"
                ])),
                Edit::RemoveIfEmpty(path(&[
                    "shell_environment_policy",
                    "filters"
                ])),
            ][..],
        )
    );
}
