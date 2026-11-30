use std::path::{Path, PathBuf};

use agents::Effort;

use super::{
    ClaudeOptions, PermissionMode, Resume, Sandbox, SessionId, SettingSource,
    VersionPolicy, command,
};
use install::Home;

fn checked_env(
    std: &std::process::Command,
) -> Result<Vec<(&str, Option<&str>)>, &'static str> {
    std.get_envs()
        .filter_map(|(key, setting)| match (key.to_str(), setting) {
            (
                Some(
                    "CLAUDECODE"
                    | "CLAUDE_CODE_OAUTH_TOKEN"
                    | "CLAUDE_CODE_USE_BEDROCK"
                    | "CLAUDE_CODE_USE_VERTEX"
                    | "CLAUDE_CODE_USE_FOUNDRY"
                    | "ANTHROPIC_BASE_URL"
                    | "CLAUDE_CODE_SESSION_ID",
                ),
                None,
            ) => Some((key, None)),
            (
                Some(
                    "CLAUDE_CONFIG_DIR"
                    | "CLAUDE_CODE_PROJECT_DIR_NAME"
                    | "DISABLE_UPDATES",
                ),
                Some(value),
            ) => Some((key, value.to_str())),
            _ => None,
        })
        .map(|(key, value)| key.to_str().map(|name| (name, value)))
        .collect::<Option<Vec<(&str, Option<&str>)>>>()
        .ok_or("a variable is not UTF-8")
}

#[test]
fn resumed_session_argv() -> Result<(), Box<dyn std::error::Error>> {
    let cmd = command(
        &ClaudeOptions {
            instructions: None,
            claude_path: "/opt/claude".into(),
            home: Home::Private(PathBuf::from("/srv/conductor/home/claude")),
            credential: None,
            cwd: "/tmp".into(),
            model: Some(String::from("haiku")),
            effort: Some(Effort::XHigh),
            permission_mode: PermissionMode::Default,
            resume: Resume::Session(SessionId(String::from("0b1c"))),
            project_name: Some(agents::runtime::Session(
                0x0193_1bf3_5c1e_1ccf_b450_5525_8b83_64fa,
            )),
            setting_sources: Some(Vec::from([
                SettingSource::Project,
                SettingSource::Local,
            ])),
            stdout_log: None,
            versions: VersionPolicy::SupportedOnly,
        },
        &SessionId(String::from("0b1c")),
        Sandbox::Missing,
    );
    let std = cmd.as_std();
    let args = std
        .get_args()
        .map(|a| a.to_str())
        .collect::<Option<Vec<&str>>>()
        .ok_or("an argument is not UTF-8")?;
    assert_eq!(std.get_program(), "/opt/claude");
    assert_eq!(std.get_current_dir(), Some(Path::new("/tmp")));
    assert_eq!(
        args,
        [
            "--print",
            "--verbose",
            "--output-format",
            "stream-json",
            "--input-format",
            "stream-json",
            "--permission-mode",
            "default",
            "--resume=0b1c",
            "--model",
            "haiku",
            "--effort",
            "xhigh",
            "--setting-sources",
            "project,local",
            "--replay-user-messages",
            "--include-partial-messages",
            "--thinking-display",
            "summarized",
            "--permission-prompt-tool",
            "stdio",
        ]
    );
    assert_eq!(
        checked_env(std)?,
        [
            ("ANTHROPIC_BASE_URL", None),
            ("CLAUDECODE", None),
            ("CLAUDE_CODE_OAUTH_TOKEN", None),
            (
                "CLAUDE_CODE_PROJECT_DIR_NAME",
                Some("01JCDZ6Q0Y3K7V8M2N4P5R6S7T")
            ),
            ("CLAUDE_CODE_SESSION_ID", None),
            ("CLAUDE_CODE_USE_BEDROCK", None),
            ("CLAUDE_CODE_USE_FOUNDRY", None),
            ("CLAUDE_CODE_USE_VERTEX", None),
            ("CLAUDE_CONFIG_DIR", Some("/srv/conductor/home/claude")),
            ("DISABLE_UPDATES", Some("1")),
        ]
    );
    Ok(())
}
