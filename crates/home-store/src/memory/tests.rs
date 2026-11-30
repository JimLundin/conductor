use home::canvas::{CanvasError, Stray, StrayReason};

use super::Memory;
use crate::{Plant, contract};

#[tokio::test]
async fn the_in_memory_store_keeps_the_store_contract() {
    assert_eq!(
        contract(
            &mut Memory::default(),
            &[
                home::IssueId::of(&home::Slug::new(1)),
                home::IssueId::of(&home::Slug::new(2)),
            ],
            async |memory, key| memory.spoil(
                key.clone(),
                CanvasError::Json {
                    reason: String::from("expected value"),
                },
            ),
            async |memory, plant| Some(match plant {
                Plant::Unnamed { project, issue } => planted(
                    memory,
                    *project,
                    Some(issue.clone()),
                    StrayReason::Unnamed,
                ),
                Plant::Folder { project, issue } => planted(
                    memory,
                    *project,
                    Some(issue.clone()),
                    StrayReason::Folder,
                ),
                Plant::NotAnIssue(project) => {
                    planted(memory, *project, None, StrayReason::NotAnIssue)
                }
            })
        )
        .await,
        Ok(())
    );
}

fn planted(
    memory: &mut Memory,
    project: home::ProjectId,
    issue: Option<home::IssueId>,
    reason: StrayReason,
) -> String {
    let place = format!("{project}/{issue:?}/{reason:?}");
    memory.stray(
        project,
        issue,
        Stray {
            place: place.clone(),
            reason,
        },
    );
    place
}
