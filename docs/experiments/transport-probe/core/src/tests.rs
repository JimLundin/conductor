use super::*;

#[test]
fn accepts_only_complete_ref_evidence() {
    let good = [(String::from(REF), None)];
    assert!(accepted(true, &good));
    assert!(!accepted(false, &good));
    assert!(!accepted(true, &[]));
    assert!(!accepted(
        true,
        &[(String::from(REF), Some(String::from("denied")))]
    ));
    assert!(!accepted(true, &[(String::from("refs/heads/other"), None)]));
}

#[test]
fn refuses_stale_remote_and_wrong_revision() {
    let updates =
        [(String::from("old"), String::from("new"), String::from(REF))];
    assert!(negotiation("old", "new", &updates));
    assert!(!negotiation("stale", "new", &updates));
    assert!(!negotiation("old", "other", &updates));
    assert!(!negotiation("old", "new", &[]));
}

#[test]
fn authentication_and_rate_limit_are_distinct() {
    assert_eq!(failure(401, None, false), Failure::Authentication);
    assert_eq!(failure(403, None, false), Failure::Access);
    assert_eq!(failure(404, None, false), Failure::Access);
    assert_eq!(failure(403, Some(0), false), Failure::RateLimited);
    assert_eq!(failure(403, None, true), Failure::RateLimited);
    assert_eq!(failure(429, None, false), Failure::RateLimited);
    assert_eq!(failure(503, None, false), Failure::Unavailable);
}

#[test]
fn credentials_refuse_unknown_types_and_bound_repeated_challenges() {
    assert_eq!(
        credential(Transport::Https, false, false, true, 1),
        Credential::Token
    );
    assert_eq!(
        credential(Transport::Ssh, false, true, false, 1),
        Credential::Agent
    );
    assert_eq!(
        credential(Transport::Ssh, true, false, false, 1),
        Credential::Username
    );
    assert_eq!(
        credential(Transport::Ssh, false, false, true, 1),
        Credential::Refuse
    );
    assert_eq!(
        credential(Transport::Https, false, false, true, 3),
        Credential::Refuse
    );
}
