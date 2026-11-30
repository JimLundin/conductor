use super::*;

fn id(text: &str) -> IssueId {
    crate::id::issue_id(text)
}

#[test]
fn an_issue_id_that_is_a_ref_name_names_its_branch() {
    assert_eq!(crate::flow::graph::branch_of(&id("146"), None), "issue/146");
}

#[test]
fn an_issue_id_that_is_no_ref_name_has_a_bounded_digest_as_its_branch() {
    let identity = id(&"https://tracker/~".repeat(30));
    let branch = crate::flow::graph::branch_of(&identity, None);
    assert_eq!(branch.len(), 70);
    assert!(branch.starts_with("issue/"));
    assert!(branch[6..].bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_ne!(branch, crate::flow::graph::branch_of(&id("other/1"), None));
}

#[test]
fn another_issue_cannot_claim_a_recorded_branch_in_the_same_repository() {
    let owner = Owner {
        repository: Repository(String::from("repo")),
        issue: id("rest-1"),
        branch: String::from("shared"),
    };
    assert_eq!(
        reserve(
            &owner.repository,
            &id("rest-2"),
            "shared",
            false,
            core::slice::from_ref(&owner)
        ),
        Err(Conflict::OtherOwner(owner))
    );
}

#[test]
fn an_existing_owners_choice_survives_a_changed_proposed_branch() {
    let owner = Owner {
        repository: Repository(String::from("repo")),
        issue: id("rest-1"),
        branch: String::from("kept"),
    };
    assert_eq!(
        reserve(
            &owner.repository,
            &owner.issue,
            "changed",
            true,
            core::slice::from_ref(&owner)
        ),
        Ok(Reservation::Existing(owner))
    );
}
