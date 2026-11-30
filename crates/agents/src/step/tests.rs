use super::{Step, reasoning, reasoning_delta};
use crate::Output;

#[test]
fn reasoning_shows_only_when_it_has_text() {
    let text = || String::from("thinking");
    assert_eq!(
        [reasoning(text()), reasoning(String::new())],
        [Some(Step::Emit(Output::Reasoning { text: text() })), None]
    );
    assert_eq!(
        [reasoning_delta(text()), reasoning_delta(String::new())],
        [
            Some(Step::Emit(Output::ReasoningDelta { text: text() })),
            None
        ]
    );
}
