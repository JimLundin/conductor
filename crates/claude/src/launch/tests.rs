use agents::Effort;
use agents::{HomeKind, Invocation, Note, Var, runtime};
use serde_json::json;

use super::{
    Launch, Resume, Sandbox, SettingSource, VersionPolicy, admit, cli, profile,
    reported_refusal, sandbox, session, unprotected,
};
use crate::{
    ClaudeCredential, ClaudeEvent, PermissionMode, SessionId,
    UnsupportedVersion,
};

#[test]
fn the_profile_runs_claude_in_its_private_home() {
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
            "settings.json",
            [
                Invocation::of(private.clone(), &["--version"]),
                Invocation::of(private.clone(), &["auth", "status"]),
                Invocation::of(private, &["auth", "login", "--claudeai"]),
            ]
        )
    );
}

fn id(text: &str) -> SessionId {
    SessionId(String::from(text))
}

#[test]
fn instructions_are_appended_to_the_system_prompt() {
    let told = Launch {
        instructions: Some(String::from("-- Be brief.")),
        ..launch(Resume::Fresh)
    };
    assert!(
        super::session_args(&told)
            .contains(&String::from("--append-system-prompt=-- Be brief."))
    );
    assert!(
        !super::session_args(&launch(Resume::Fresh))
            .iter()
            .any(|arg| arg.starts_with("--append-system-prompt"))
    );
}

fn launch(resume: Resume) -> Launch {
    Launch {
        instructions: None,
        home: HomeKind::User,
        credential: None,
        project_name: None,
        permission_mode: PermissionMode::Default,
        resume,
        id: id("new-session"),
        model: None,
        effort: None,
        setting_sources: None,
        sandbox: Sandbox::Missing,
    }
}

fn set(name: &str, value: &str) -> Var {
    Var::set(name, value)
}

#[test]
fn only_the_requested_sessions_missing_transcript_is_missing() {
    let resume = Resume::Session(id("target"));
    let reason = |session: &str| {
        format!("No conversation found with session ID: {session}")
    };
    assert_eq!(
        [
            resume.missing(&reason("target")),
            resume.missing(&reason("another-session")),
            Resume::Fresh.missing(&reason("target")),
        ],
        [Some(id("target")), None, None]
    );
}

#[test]
fn a_fresh_session_takes_its_id_and_options_follow_the_resume() {
    let args = session(&Launch {
        model: Some(String::from("haiku")),
        effort: Some(Effort::XHigh),
        setting_sources: Some(Vec::from([
            SettingSource::User,
            SettingSource::Local,
        ])),
        ..launch(Resume::Fresh)
    })
    .args;
    assert_eq!(
        &args[8..16],
        [
            "--session-id",
            "new-session",
            "--model",
            "haiku",
            "--effort",
            "xhigh",
            "--setting-sources",
            "user,local",
        ]
    );
}

#[test]
fn a_direct_key_uses_the_anthropic_endpoint_and_scrubs_subprocesses() {
    let launch = Launch {
        home: HomeKind::Private,
        credential: Some(ClaudeCredential::ApiKey {
            key: String::from("synthetic-api-key"),
        }),
        sandbox: Sandbox::Available,
        ..launch(Resume::Fresh)
    };
    let invoked = session(&launch);
    assert!(
        invoked
            .env
            .contains(&set("ANTHROPIC_API_KEY", "synthetic-api-key"))
    );
    assert!(
        invoked
            .env
            .contains(&set("ANTHROPIC_BASE_URL", "https://api.anthropic.com"))
    );
    assert!(
        invoked
            .env
            .contains(&set("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1"))
    );
    assert!(
        invoked
            .args
            .iter()
            .all(|arg| !arg.contains("synthetic-api-key"))
    );
}

#[test]
fn a_setup_token_is_supplied_only_in_the_environment() {
    let launch = Launch {
        home: HomeKind::Private,
        credential: Some(ClaudeCredential::SetupToken {
            token: String::from("synthetic-setup-token"),
        }),
        sandbox: Sandbox::Available,
        ..launch(Resume::Fresh)
    };
    let invocation = session(&launch);
    assert!(
        invocation
            .env
            .contains(&set("CLAUDE_CODE_OAUTH_TOKEN", "synthetic-setup-token"))
    );
    assert!(invocation.env.contains(&Var::remove("ANTHROPIC_API_KEY")));
    assert!(
        invocation
            .env
            .contains(&set("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1"))
    );
    assert!(
        invocation
            .args
            .iter()
            .all(|arg| !arg.contains("synthetic-setup-token"))
    );
}

#[test]
fn a_private_home_drops_inherited_sign_ins_and_a_gateway_scrubs_where_sandboxed()
 {
    let gateway = Launch {
        home: HomeKind::Private,
        credential: Some(ClaudeCredential::Gateway {
            base_url: String::from("https://gateway.example"),
            token: String::from("secret"),
        }),
        project_name: Some(runtime::Session(
            0x0193_1bf3_5c1e_1ccf_b450_5525_8b83_64fa,
        )),
        sandbox: Sandbox::Available,
        ..launch(Resume::Fresh)
    };
    let env = session(&gateway).env;
    let unscrubbed = session(&Launch {
        sandbox: Sandbox::Missing,
        ..gateway
    })
    .env;
    assert_eq!(
        (&env[..2], &env[8..10], &env[21..], unscrubbed.last(),),
        (
            &[
                set("DISABLE_UPDATES", "1"),
                Var::remove("ANTHROPIC_API_KEY")
            ][..],
            &[
                Var::remove("CLAUDE_CONFIG_DIR"),
                Var::Home(String::from("CLAUDE_CONFIG_DIR")),
            ][..],
            &[
                set(
                    "CLAUDE_CODE_PROJECT_DIR_NAME",
                    "01JCDZ6Q0Y3K7V8M2N4P5R6S7T"
                ),
                set("ANTHROPIC_BASE_URL", "https://gateway.example"),
                set("ANTHROPIC_AUTH_TOKEN", "secret"),
                set("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1"),
                set("CLAUDE_CODE_ENABLE_TASKS", "0"),
                set("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1"),
            ][..],
            Some(&set("CLAUDE_CODE_ENABLE_TASKS", "0")),
        )
    );
}

#[test]
fn the_users_home_keeps_its_sign_in_and_signs_in_with_claudeai() {
    assert_eq!(
        super::login(HomeKind::User),
        Invocation {
            env: [
                Vec::from([set("DISABLE_UPDATES", "1")]),
                super::removed(super::PARENT_SESSION_VARS),
            ]
            .concat(),
            args: ["auth", "login", "--claudeai"].map(String::from).into(),
        }
    );
}

#[test]
fn the_sandbox_runs_on_macos_and_on_linux_with_its_tools() {
    assert_eq!(
        [
            sandbox("macos", false, ""),
            sandbox("linux", true, ""),
            sandbox("linux", false, ""),
            sandbox("windows", true, ""),
        ],
        [
            Sandbox::Available,
            Sandbox::Available,
            Sandbox::Missing,
            Sandbox::Missing,
        ]
    );
}

#[test]
fn the_first_result_with_errors_says_why_the_cli_refused() {
    let finished = |errors: &[&str]| ClaudeEvent::TurnFinished {
        subtype: String::from("error_during_execution"),
        outcome: agents::TurnOutcome::Failed {
            message: String::from("failed"),
        },
        terminal_reason: None,
        session_id: id("s"),
        errors: errors.iter().copied().map(String::from).collect(),
    };
    assert_eq!(
        (
            reported_refusal(Vec::from([
                ClaudeEvent::StreamDelta {
                    text: String::from("…"),
                },
                finished(&[]),
                finished(&["first", "second"]),
            ])),
            reported_refusal(Vec::new()),
        ),
        (Some(String::from("first; second")), None)
    );
}

#[test]
fn an_untested_version_runs_only_when_the_policy_allows_it() {
    let old = || json!({ "claude_code_version": "1.0.0" });
    assert_eq!(
        [
            admit(old(), VersionPolicy::AllowUntested),
            admit(json!({}), VersionPolicy::AllowUntested),
            admit(json!({}), VersionPolicy::SupportedOnly),
            admit(
                json!({ "claude_code_version": "2.1.316" }),
                VersionPolicy::SupportedOnly
            ),
        ],
        [
            Ok(Some(Note::Untested {
                provider: crate::PROVIDER,
                found: String::from("1.0.0"),
                supported: String::from("2.1.316 to 2.1.322"),
            })),
            Ok(Some(Note::Unversioned {
                provider: crate::PROVIDER,
            })),
            Err(UnsupportedVersion::Unreported),
            Ok(None)
        ]
    );
}

#[test]
fn only_an_unsandboxed_gateway_is_warned_about() {
    let gateway = ClaudeCredential::Gateway {
        base_url: String::from("https://gateway.example"),
        token: String::from("secret"),
    };
    assert_eq!(
        [
            unprotected(Some(&gateway), Sandbox::Missing),
            unprotected(Some(&gateway), Sandbox::Available),
            unprotected(None, Sandbox::Missing),
        ],
        [
            Some(Note::CredentialExposed {
                provider: crate::PROVIDER
            }),
            None,
            None
        ]
    );
}

#[test]
fn wsl1_cannot_sandbox_even_with_bubblewrap_and_socat() {
    assert_eq!(
        [
            sandbox("linux", true, "4.4.0-19041-Microsoft"),
            sandbox("linux", true, "5.15.167.4-microsoft-standard-WSL2"),
            sandbox("linux", true, "6.12.0-generic"),
            sandbox("linux", false, "6.12.0-generic"),
        ],
        [
            Sandbox::Missing,
            Sandbox::Available,
            Sandbox::Available,
            Sandbox::Missing,
        ]
    );
}
