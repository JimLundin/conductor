use alloc::string::{String, ToString};

use alloc::vec::Vec;

use super::{Datum, Entry, LogEvent};

#[test]
fn a_datum_crosses_the_wire_tagged_and_reads_back_as_written() {
    for datum in [
        Datum::Text(String::from("high")),
        Datum::Texts(Vec::from([String::from("app")])),
        Datum::Texts(Vec::new()),
        Datum::Bool(true),
    ] {
        let bytes = postcard::to_allocvec(&datum);
        assert_eq!(
            bytes.and_then(|written| postcard::from_bytes::<Datum>(&written)),
            Ok(datum)
        );
    }
}

fn entry(event: LogEvent, text: &str) -> Entry {
    Entry {
        at: Some(String::from("2026-11-22T17:26:37Z")),
        by: Some(String::from("laptop·claude")),
        event,
        text: String::from(text),
    }
}

#[test]
fn a_log_line_reads_back_as_the_entry_that_wrote_it() {
    let entries = [
        entry(LogEvent::Note, "opened."),
        entry(
            LogEvent::Status {
                from: String::from("open"),
                to: String::from("done"),
            },
            "landed: and merged",
        ),
        entry(
            LogEvent::Stage {
                from: String::from("none"),
                to: String::from("build"),
            },
            "",
        ),
    ];
    for written in entries {
        assert_eq!(Entry::of(&written.to_string()), written);
    }
}

#[test]
fn a_line_that_names_no_time_and_no_one_is_a_note_as_written() {
    for line in ["just words", "someone note: no time", "a b c d: e"] {
        assert_eq!(
            Entry::of(line),
            Entry {
                at: None,
                by: None,
                event: LogEvent::Note,
                text: String::from(line),
            }
        );
    }
}
