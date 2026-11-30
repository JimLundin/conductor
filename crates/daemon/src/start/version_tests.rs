#[tokio::test]
async fn a_pending_version_probe_times_out() {
    let mut cli = tokio::process::Command::new("sleep");
    cli.arg("3600");
    let result = super::version_within(cli, std::time::Duration::ZERO).await;
    assert_eq!(
        result.err().as_deref(),
        Some("the CLI version probe timed out")
    );
}
