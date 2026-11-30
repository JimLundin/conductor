use super::{
    Head, Index, Observation, Preconditions, Progress, Step, next,
};
use crate::Receipt;

const PREPARED: Observation = Observation {
    receipt: Receipt::Missing,
    preconditions: Preconditions {
        owned: true,
        retained: true,
        files_unchanged: true,
    },
    index: Index::Original,
    head: Head::Original,
    progress: Progress::Prepared,
    history_unchanged: true,
};

#[test]
fn partial_staging_and_unattributed_effects_refuse() {
    assert_eq!(
        next(Observation {
            index: Index::Changed,
            ..PREPARED
        }),
        Step::Refuse
    );
    assert_eq!(
        next(Observation {
            head: Head::Candidate,
            ..PREPARED
        }),
        Step::Refuse
    );
    assert_eq!(
        next(Observation {
            progress: Progress::Invalid,
            ..PREPARED
        }),
        Step::Refuse
    );
}

#[test]
fn uncertain_index_and_branch_rewrites_refuse() {
    assert_eq!(
        next(Observation {
            progress: Progress::IndexStarted,
            history_unchanged: false,
            ..PREPARED
        }),
        Step::Refuse
    );
    assert_eq!(
        next(Observation {
            progress: Progress::BranchStarted,
            ..PREPARED
        }),
        Step::Refuse
    );
    assert_eq!(
        next(Observation {
            preconditions: Preconditions {
                retained: false,
                ..PREPARED.preconditions
            },
            ..PREPARED
        }),
        Step::Refuse
    );
}

#[test]
fn complete_receipt_never_repairs_later_user_edits() {
    assert_eq!(
        next(Observation {
            receipt: Receipt::Matches,
            preconditions: Preconditions {
                owned: false,
                retained: false,
                files_unchanged: false
            },
            index: Index::Changed,
            head: Head::Changed,
            ..PREPARED
        }),
        Step::Completed
    );
}
