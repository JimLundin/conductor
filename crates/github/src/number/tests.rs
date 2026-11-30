use super::{ISSUER, IssueNumber};
use alloc::string::ToString;

#[test]
fn the_github_tracker_round_trips_its_own_issue_numbers() {
    let read = ISSUER.read("146");
    assert_eq!(
        read.as_ref().map(ToString::to_string).as_deref(),
        Some("146")
    );
    assert_eq!(
        read.and_then(|id| id.tracked::<IssueNumber>()),
        IssueNumber::new(146)
    );
}

#[test]
fn the_github_tracker_refuses_a_non_numeric_id() {
    assert_eq!(
        ["team42/7", "0tm7aaaa", "", "0", "007", "+7", "7 "]
            .map(|text| ISSUER.read(text)),
        [None, None, None, None, None, None, None]
    );
}
