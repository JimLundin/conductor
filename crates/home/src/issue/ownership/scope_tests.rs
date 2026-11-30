use super::*;

#[test]
fn identical_branch_names_can_be_owned_in_different_repositories() {
    let issue = crate::id::issue_id("rest-42");
    let owner = Owner {
        repository: Repository(String::from("repo-one")),
        issue: issue.clone(),
        branch: String::from("chosen"),
    };
    assert!(matches!(
        reserve(
            &Repository(String::from("repo-two")),
            &issue,
            "chosen",
            false,
            &[owner]
        ),
        Ok(Reservation::Record(_))
    ));
}

#[test]
fn a_branch_without_an_owner_record_requires_reconciliation() {
    let issue = crate::id::issue_id("rest-42");
    assert_eq!(
        reserve(
            &Repository(String::from("repo")),
            &issue,
            "chosen",
            true,
            &[]
        ),
        Err(Conflict::UnrecordedBranch)
    );
}
