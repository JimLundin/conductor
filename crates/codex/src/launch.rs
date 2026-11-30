use agents::{Config, HomeKind, Invocation, Profile, Reported, Var};

use crate::CodexCredential;
use crate::prelude::*;

const PROVIDER_ID: &str = "conductor";
pub const KEY_VAR: &str = "CONDUCTOR_CODEX_KEY";
const AUTH_FILE: &str = "auth.json";

#[must_use]
pub fn cli(home: HomeKind) -> Invocation {
    let env = match home {
        HomeKind::User => Vec::new(),
        HomeKind::Private => Vec::from([
            Var::remove("CODEX_HOME"),
            Var::remove(KEY_VAR),
            Var::remove("OPENAI_API_KEY"),
            Var::remove("CODEX_API_KEY"),
            Var::remove("OPENAI_BASE_URL"),
            Var::Home(String::from("CODEX_HOME")),
        ]),
    };
    Invocation::of(env, &[])
}

#[must_use]
pub fn login_status(home: HomeKind) -> Invocation {
    Invocation::of(cli(home).env, &["login", "status"])
}

#[must_use]
pub fn login(home: HomeKind) -> Invocation {
    Invocation::of(cli(home).env, &["login", "--device-auth"])
}

#[must_use]
pub fn profile() -> Profile {
    Profile {
        provider: crate::PROVIDER,
        info: crate::info(),
        instructions_file: String::from("AGENTS.md"),
        config: Config {
            file: String::from("config.toml"),
            contents: String::from("check_for_update_on_startup = false\n"),
        },
        version: Invocation::of(cli(HomeKind::Private).env, &["--version"]),
        status: login_status(HomeKind::Private),
        account: Reported::File(String::from(AUTH_FILE)),
        sign_in: crate::sign_in(),
    }
}

#[must_use]
pub fn app_server(
    home: HomeKind,
    credential: Option<&CodexCredential>,
) -> Invocation {
    let key = credential.map(|stored| match stored {
        CodexCredential::ApiKey { key }
        | CodexCredential::Provider { key, .. } => Var::set(KEY_VAR, key),
    });
    Invocation::of(
        cli(home).env.into_iter().chain(key).collect(),
        &[
            "-c",
            "analytics.enabled=false",
            "app-server",
            "--listen",
            "stdio://",
        ],
    )
}

#[must_use]
pub fn version(user_agent: &str) -> Option<&str> {
    user_agent
        .split_whitespace()
        .next()?
        .split_once('/')
        .map(|(_, version)| version)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Remove(Vec<String>),
    Set {
        path: Vec<String>,
        value: String,
    },
    Table {
        path: Vec<String>,
        entries: Vec<(String, String)>,
    },
    RemoveIfEmpty(Vec<String>),
}

fn path(keys: &[&str]) -> Vec<String> {
    keys.iter().copied().map(String::from).collect()
}

const SHELL_ENV_FILTERS: [&str; 2] = ["shell_environment_policy", "filters"];

#[must_use]
pub fn config_edits(credential: Option<&CodexCredential>) -> Vec<Edit> {
    let base = Vec::from([
        Edit::Remove(path(&["model_provider"])),
        Edit::Remove(path(&["model"])),
    ]);
    let ours = match credential {
        Some(CodexCredential::Provider {
            name,
            base_url,
            model,
            ..
        }) => {
            let mut edits = provider_edits(name, base_url);
            edits.push(Edit::Set {
                path: path(&["model"]),
                value: model.clone(),
            });
            edits
        }
        Some(CodexCredential::ApiKey { .. }) => {
            provider_edits("OpenAI", "https://api.openai.com/v1")
        }
        None => Vec::from([
            Edit::Remove(path(&["model_providers", PROVIDER_ID])),
            Edit::Remove(path(&[
                SHELL_ENV_FILTERS[0],
                SHELL_ENV_FILTERS[1],
                KEY_VAR,
            ])),
            Edit::RemoveIfEmpty(path(&SHELL_ENV_FILTERS)),
        ]),
    };
    [base, ours].concat()
}

fn provider_edits(name: &str, base_url: &str) -> Vec<Edit> {
    Vec::from([
        Edit::Table {
            path: path(&["model_providers", PROVIDER_ID]),
            entries: [
                ("name", name),
                ("base_url", base_url),
                ("env_key", KEY_VAR),
                ("wire_api", "responses"),
            ]
            .map(|(key, value)| (String::from(key), String::from(value)))
            .into(),
        },
        Edit::Set {
            path: path(&[SHELL_ENV_FILTERS[0], SHELL_ENV_FILTERS[1], KEY_VAR]),
            value: String::from("exclude"),
        },
        Edit::Set {
            path: path(&["model_provider"]),
            value: String::from(PROVIDER_ID),
        },
    ])
}

#[cfg(test)]
mod tests;
