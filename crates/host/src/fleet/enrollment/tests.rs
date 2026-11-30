use alloc::format;

use super::EnrollmentToken;

const TOKEN: EnrollmentToken = EnrollmentToken::from_bytes([1; 16]);

#[test]
fn only_the_same_enrollment_token_checks() {
    assert!(TOKEN.check(&EnrollmentToken::from_bytes([1; 16])).is_ok());
    assert!(TOKEN.check(&EnrollmentToken::from_bytes([2; 16])).is_err());
}

#[test]
fn enrollment_token_hides_in_debug() {
    assert_eq!(format!("{TOKEN:?}"), "EnrollmentToken(..)");
}

#[test]
fn enrollment_token_is_its_sixteen_bytes_on_the_fleet_protocol()
-> Result<(), postcard::Error> {
    assert_eq!(postcard::to_allocvec(&TOKEN)?, [1; 16]);
    Ok(())
}
