use super::{Due, Milestone, State, decode, encode};

#[test]
fn a_due_date_is_a_day_of_the_calendar_written_yyyy_mm_dd() {
    assert_eq!(
        Due::parse("2026-12-01").map(|due| due.to_string()),
        Some(String::from("2026-12-01"))
    );
    for wrong in ["2026-02-30", "2026-13-01", "2026-1-01", "26-12-01", "soon"] {
        assert_eq!(Due::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn a_milestone_file_holds_its_title_state_and_due_date_above_its_description() {
    let milestone = Milestone {
        title: String::from("3. Owned playable slice"),
        due: Due::parse("2026-12-01"),
        state: State::Closed,
        description: String::from("Every table loads."),
    };
    let text = encode(&milestone);
    assert_eq!(
        text,
        "+++\ntitle = \"3. Owned playable slice\"\nstate = \"closed\"\ndue = 2026-12-01\n+++\n\nEvery table loads.\n"
    );
    assert_eq!(decode(&text), Ok(milestone));
}

#[test]
fn a_milestone_file_without_a_state_is_refused() {
    assert_eq!(
        decode("+++\ntitle = \"Beta\"\n+++\n"),
        Err(String::from("its state is neither open nor closed"))
    );
}
