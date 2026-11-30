use super::{Failure, Pick, Shown, SignIn, Word, plain};
use crate::Invocation;

fn lines(text: &str) -> Vec<String> {
    text.lines().map(plain).collect()
}

fn device() -> SignIn {
    SignIn {
        run: Invocation::default(),
        link: Pick {
            after: String::from("Open this link"),
            word: Word::Link,
        },
        code: Some(Pick {
            after: String::from("one-time code"),
            word: Word::Code,
        }),
        paste: false,
        failures: Vec::from([Failure {
            says: String::from("timed out"),
            means: String::from("The code expired."),
        }]),
    }
}

#[test]
fn escapes_are_dropped_and_other_text_kept() {
    assert_eq!(
        [
            plain("\u{1b}[94mhttps://example.test/x\u{1b}[0m"),
            plain("a\u{1b}[1;2mb\u{1b}"),
            plain("\u{1b}Mtext"),
            plain("plain…"),
        ],
        [
            String::from("https://example.test/x"),
            String::from("ab"),
            String::from("text"),
            String::from("plain…"),
        ]
    );
}

#[test]
fn a_pick_takes_the_first_word_of_its_shape_after_its_text() {
    let output = lines(
        "Open this link in your browser\n   https://example.test/device\n2. Enter this one-time code (expires in 15 minutes)\n   AB12-CD34E\n",
    );
    assert_eq!(
        device().shown(&output),
        Some(Shown {
            link: String::from("https://example.test/device"),
            code: Some(String::from("AB12-CD34E")),
        })
    );
}

#[test]
fn skips_unusable_candidates_and_strips_terminal_links() {
    let output = lines(concat!(
        "Open this link https:// https:///invalid https://[invalid]\n",
        "\u{1b}]8;;https://invisible.example\u{1b}\\",
        "\u{1b}[94mhttps://example.test/device?session=test\u{1b}[0m",
        "\u{1b}]8;;\u{7}\n",
        "Enter this one-time code ------\nAB12-CD34E\n",
    ));
    assert_eq!(
        device().shown(&output),
        Some(Shown {
            link: String::from("https://example.test/device?session=test"),
            code: Some(String::from("AB12-CD34E")),
        })
    );
}

#[test]
fn nothing_is_shown_until_every_part_is_there() {
    let device = device();
    let partial = lines("Open this link\n  https://example.test/device\n");
    let link_only = SignIn {
        code: None,
        ..device.clone()
    };
    assert_eq!(
        (
            device.shown(&partial),
            device.shown(&lines("https://example.test/device\n")),
            link_only.shown(&partial).map(|shown| shown.link),
        ),
        (
            None,
            None,
            Some(String::from("https://example.test/device"))
        )
    );
}

#[test]
fn a_word_before_the_text_or_of_another_shape_is_not_taken() {
    let pick = Pick {
        after: String::from("code"),
        word: Word::Code,
    };
    assert_eq!(
        [
            pick.find(&lines("ABCDEF-1 code (expires in 15 minutes)\n")),
            pick.find(&lines("code ABCDE abcdef-12 ABC-123\n")),
        ],
        [None, Some(String::from("ABC-123"))]
    );
}

#[test]
fn a_failure_is_known_by_what_the_cli_says() {
    let device = device();
    assert_eq!(
        [
            device.failure("error: device auth timed out after 15 minutes"),
            device.failure("something else"),
        ],
        [Some("The code expired."), None]
    );
}

#[test]
fn a_code_never_prints() {
    assert_eq!(
        format!("{:?}", super::SignInCode(String::from("abc#def"))),
        "SignInCode(..)"
    );
}
