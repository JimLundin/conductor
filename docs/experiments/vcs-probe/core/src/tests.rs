use super::{Branch, Receipt, Recovery, recover};

#[test]
fn unpublished_intent_can_resume_without_a_concurrent_write() {
    assert_eq!(
        recover(Receipt::Missing, Branch::Expected, true),
        Recovery::Publish
    );
}

#[test]
fn completed_branch_update_repairs_its_receipt() {
    assert_eq!(
        recover(Receipt::Missing, Branch::CandidateOrDescendant, false),
        Recovery::RepairReceipt
    );
}

#[test]
fn receipt_prevents_reapplying_a_completed_attempt_after_branch_rewrite() {
    assert_eq!(
        recover(Receipt::Matches, Branch::Diverged, false),
        Recovery::Completed
    );
}

#[test]
fn uncertain_or_inconsistent_progress_requires_reconciliation() {
    assert_eq!(
        recover(Receipt::Missing, Branch::Expected, false),
        Recovery::Refuse
    );
    assert_eq!(
        recover(Receipt::Missing, Branch::Diverged, false),
        Recovery::Refuse
    );
    assert_eq!(
        recover(Receipt::Wrong, Branch::CandidateOrDescendant, false),
        Recovery::Refuse
    );
}
