use agents::Effort;
use agents::{Config, HomeKind, Invocation, Note, Profile, Reported, Var};
use serde_json::Value;

use crate::prelude::*;
use crate::{
    ClaudeCredential, ClaudeEvent, PermissionMode, SessionId,
    UnsupportedVersion, check_version,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingSource {
    User,
    Project,
    Local,
}

impl SettingSource {
    const fn wire(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Local => "local",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionPolicy {
    SupportedOnly,
    AllowUntested,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resume {
    Fresh,
    Session(SessionId),
}

impl Resume {
    #[must_use]
    pub const fn target(&self) -> Option<&SessionId> {
        match self {
            Self::Fresh => None,
            Self::Session(id) => Some(id),
        }
    }

    #[must_use]
    pub fn missing(&self, reason: &str) -> Option<SessionId> {
        match self {
            Self::Session(id)
                if reason
                    == format!(
                        "No conversation found with session ID: {}",
                        id.0
                    ) =>
            {
                Some(id.clone())
            }
            Self::Fresh | Self::Session(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sandbox {
    Available,
    Missing,
}

pub const SANDBOX_TOOLS: &[&str] = &["bwrap", "socat"];

#[must_use]
pub fn sandbox(os: &str, tools: bool, kernel_release: &str) -> Sandbox {
    let release = kernel_release.to_ascii_lowercase();
    let wsl1 = release.contains("microsoft")
        && !release.contains("microsoft-standard")
        && !release.contains("wsl2");
    match (os, tools, wsl1) {
        ("macos", _, _) | ("linux", true, false) => Sandbox::Available,
        (_, _, _) => Sandbox::Missing,
    }
}

const DAYS_SO_CLAUDE_NEVER_SWEEPS_TRANSCRIPTS: u32 = 100 * 365;

const PARENT_SESSION_VARS: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_PROJECT_DIR_NAME",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
];

const INHERITED_LOGIN: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "ANTHROPIC_BASE_URL",
    "CLAUDE_CONFIG_DIR",
];

fn removed(names: &[&str]) -> Vec<Var> {
    names.iter().map(|name| Var::remove(name)).collect()
}

#[must_use]
pub fn cli(home: HomeKind) -> Invocation {
    let own_home = match home {
        HomeKind::User => Vec::new(),
        HomeKind::Private => [
            removed(INHERITED_LOGIN),
            Vec::from([Var::Home(String::from("CLAUDE_CONFIG_DIR"))]),
        ]
        .concat(),
    };
    Invocation::of(
        [
            Vec::from([Var::set("DISABLE_UPDATES", "1")]),
            own_home,
            removed(PARENT_SESSION_VARS),
        ]
        .concat(),
        &[],
    )
}

#[must_use]
pub fn auth_status(home: HomeKind) -> Invocation {
    Invocation::of(cli(home).env, &["auth", "status"])
}

#[must_use]
pub fn login(home: HomeKind) -> Invocation {
    Invocation::of(cli(home).env, &["auth", "login", "--claudeai"])
}

#[must_use]
pub fn profile() -> Profile {
    Profile {
        provider: crate::PROVIDER,
        info: crate::info(),
        instructions_file: String::from("CLAUDE.md"),
        config: Config {
            file: String::from("settings.json"),
            contents: format!(
                "{{\n  \"cleanupPeriodDays\": {DAYS_SO_CLAUDE_NEVER_SWEEPS_TRANSCRIPTS}\n}}\n"
            ),
        },
        version: Invocation::of(cli(HomeKind::Private).env, &["--version"]),
        status: auth_status(HomeKind::Private),
        account: Reported::Status,
        sign_in: crate::sign_in(),
    }
}

#[derive(Debug, Clone)]
pub struct Launch {
    pub home: HomeKind,
    pub credential: Option<ClaudeCredential>,
    pub project_name: Option<agents::runtime::Session>,
    pub permission_mode: PermissionMode,
    pub resume: Resume,
    pub id: SessionId,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub setting_sources: Option<Vec<SettingSource>>,
    pub instructions: Option<String>,
    pub sandbox: Sandbox,
}

#[must_use]
pub fn session(launch: &Launch) -> Invocation {
    let checklist_tools = Vec::from([
        Var::set("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1"),
        Var::set("CLAUDE_CODE_ENABLE_TASKS", "0"),
    ]);
    let env = [
        cli(launch.home).env,
        launch
            .project_name
            .iter()
            .map(|session| {
                Var::set(
                    "CLAUDE_CODE_PROJECT_DIR_NAME",
                    &ulid::Ulid(session.0).to_string(),
                )
            })
            .collect(),
        credential_env(launch.credential.as_ref()),
        checklist_tools,
        sandboxed_subprocess_scrub(launch.credential.as_ref(), launch.sandbox),
    ]
    .concat();
    Invocation {
        env,
        args: session_args(launch),
    }
}

fn credential_env(credential: Option<&ClaudeCredential>) -> Vec<Var> {
    match credential {
        Some(ClaudeCredential::ApiKey { key }) => Vec::from([
            Var::set("ANTHROPIC_BASE_URL", "https://api.anthropic.com"),
            Var::set("ANTHROPIC_API_KEY", key),
        ]),
        Some(ClaudeCredential::SetupToken { token }) => Vec::from([
            Var::set("ANTHROPIC_BASE_URL", "https://api.anthropic.com"),
            Var::set("CLAUDE_CODE_OAUTH_TOKEN", token),
        ]),
        Some(ClaudeCredential::Gateway { base_url, token }) => Vec::from([
            Var::set("ANTHROPIC_BASE_URL", base_url),
            Var::set("ANTHROPIC_AUTH_TOKEN", token),
        ]),
        None => Vec::new(),
    }
}

fn sandboxed_subprocess_scrub(
    credential: Option<&ClaudeCredential>,
    sandbox: Sandbox,
) -> Vec<Var> {
    match (credential, sandbox) {
        (Some(_), Sandbox::Available) => {
            Vec::from([Var::set("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1")])
        }
        (Some(_), Sandbox::Missing) | (None, _) => Vec::new(),
    }
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().copied().map(String::from).collect()
}

fn session_args(launch: &Launch) -> Vec<String> {
    let model = launch
        .model
        .iter()
        .flat_map(|model| [String::from("--model"), model.clone()]);
    let effort = launch
        .effort
        .iter()
        .flat_map(|effort| strings(&["--effort", effort.wire()]));
    let sources = launch.setting_sources.iter().flat_map(|sources| {
        let names = sources
            .iter()
            .map(|source| source.wire())
            .collect::<Vec<&str>>()
            .join(",");
        [String::from("--setting-sources"), names]
    });
    let instructions = launch
        .instructions
        .iter()
        .map(|text| format!("--append-system-prompt={text}"));
    [
        strings(&[
            "--print",
            "--verbose",
            "--output-format",
            "stream-json",
            "--input-format",
            "stream-json",
            "--permission-mode",
            launch.permission_mode.wire(),
        ]),
        resume_args(&launch.resume, &launch.id),
        model
            .chain(effort)
            .chain(sources)
            .chain(instructions)
            .collect(),
        strings(&[
            "--replay-user-messages",
            "--include-partial-messages",
            "--thinking-display",
            "summarized",
            "--permission-prompt-tool",
            "stdio",
        ]),
    ]
    .concat()
}

fn resume_args(resume: &Resume, id: &SessionId) -> Vec<String> {
    match resume {
        Resume::Fresh => strings(&["--session-id", &id.0]),
        Resume::Session(session) => {
            Vec::from([format!("--resume={}", session.0)])
        }
    }
}

#[must_use]
pub fn reported_refusal(events: Vec<ClaudeEvent>) -> Option<String> {
    events.into_iter().find_map(|event| match event {
        ClaudeEvent::TurnFinished { errors, .. } => {
            errors.first().map(|_| errors.join("; "))
        }
        _ => None,
    })
}

pub fn admit(
    initialize: Value,
    policy: VersionPolicy,
) -> Result<Option<Note>, UnsupportedVersion> {
    match (check_version(initialize), policy) {
        (Ok(()), _) => Ok(None),
        (
            Err(UnsupportedVersion::Outside { found, supported }),
            VersionPolicy::AllowUntested,
        ) => Ok(Some(Note::Untested {
            provider: crate::PROVIDER,
            found,
            supported,
        })),
        (Err(UnsupportedVersion::Unreported), VersionPolicy::AllowUntested) => {
            Ok(Some(Note::Unversioned {
                provider: crate::PROVIDER,
            }))
        }
        (Err(unsupported), VersionPolicy::SupportedOnly) => Err(unsupported),
    }
}

#[must_use]
pub const fn unprotected(
    credential: Option<&ClaudeCredential>,
    sandbox: Sandbox,
) -> Option<Note> {
    match (credential, sandbox) {
        (Some(_), Sandbox::Missing) => Some(Note::CredentialExposed {
            provider: crate::PROVIDER,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
