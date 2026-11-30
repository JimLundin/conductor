use super::{Mismatch, kept, verify};

#[test]
fn an_install_keeps_only_the_lock_and_its_version() {
    assert_eq!(
        ["1.0.0", "lock", "0.9.0", "1.0.0.download", "1.0.0.unpack"]
            .map(|name| kept(name, "1.0.0")),
        [true, true, false, false, false]
    );
}

#[test]
fn only_the_pinned_digest_verifies() {
    assert_eq!(
        [
            verify(String::from("ab"), "ab"),
            verify(String::from("cd"), "ab")
        ],
        [
            Ok(()),
            Err(Mismatch {
                found: String::from("cd"),
                expected: String::from("ab"),
            })
        ]
    );
}
