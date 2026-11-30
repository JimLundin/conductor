use std::path::Path;

use super::{Home, ServerOptions, command};

#[test]
fn app_server_argv() -> Result<(), Box<dyn std::error::Error>> {
    let cmd = command(&ServerOptions {
        codex_path: "/opt/codex".into(),
        home: Home::User,
        credential: None,
        cwd: "/tmp".into(),
    });
    let std = cmd.as_std();
    let args = std
        .get_args()
        .map(|a| a.to_str())
        .collect::<Option<Vec<&str>>>()
        .ok_or("an argument is not UTF-8")?;
    assert_eq!(std.get_program(), "/opt/codex");
    assert_eq!(std.get_current_dir(), Some(Path::new("/tmp")));
    assert_eq!(
        args,
        [
            "-c",
            "analytics.enabled=false",
            "app-server",
            "--listen",
            "stdio://"
        ]
    );
    Ok(())
}
