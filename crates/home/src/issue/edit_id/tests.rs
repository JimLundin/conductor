use super::EditId;

const MAX: &str = r#""7ZZZZZZZZZZZZZZZZZZZZZZZZZ""#;

#[test]
fn an_edit_id_is_written_as_the_ulid_crate_writes_a_ulid() {
    assert_eq!(
        serde_json::to_string(&EditId(u128::MAX)).ok().as_deref(),
        Some(MAX)
    );
}

#[test]
fn an_edit_id_in_lower_case_reads_as_in_upper_case() {
    assert_eq!(
        serde_json::from_str::<EditId>(&MAX.to_ascii_lowercase()).ok(),
        Some(EditId(u128::MAX))
    );
}

#[test]
fn postcard_writes_an_edit_id_as_its_number() {
    let id = 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef_u128;
    assert_eq!(
        postcard::to_allocvec(&EditId(id)).ok(),
        postcard::to_allocvec(&id).ok()
    );
}

#[test]
fn only_26_crockford_digits_with_a_first_below_8_are_an_edit_id() {
    for text in [
        r#""""#,
        r#""0000000000000000000000000""#,
        r#""80000000000000000000000000""#,
        r#""0000000000000000000000000U""#,
    ] {
        assert!(serde_json::from_str::<EditId>(text).is_err(), "{text}");
    }
}
