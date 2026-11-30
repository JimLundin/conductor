#[test]
fn local_issue_ids_count_from_the_start_of_2026() {
    let seconds = super::LOCAL_ID_EPOCH.0;
    assert_eq!(
        (seconds % 86_400, crate::calendar::civil(seconds / 86_400)),
        (0, (2026, 1, 1))
    );
}
