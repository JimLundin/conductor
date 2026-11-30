use super::*;
use secrecy::SecretString;
#[test]
fn token_is_returned_only_for_its_configured_repository_and_bounded_challenge()
{
    let url = "https://github.com/owner/project.git";
    let credential =
        Credentials::https(String::from(url), SecretString::from("synthetic"));
    let challenge_type = CredentialType::USER_PASS_PLAINTEXT;
    assert!(respond(&credential, url, challenge_type, 1).is_ok());
    for wrong in [
        "http://github.com/owner/project.git",
        "https://other.test/owner/project.git",
        "https://github.com/other/repo.git",
    ] {
        assert!(respond(&credential, wrong, challenge_type, 1).is_err());
    }
    assert!(respond(&credential, url, CredentialType::SSH_KEY, 1).is_err());
    assert!(respond(&credential, url, challenge_type, 3).is_err());
}
