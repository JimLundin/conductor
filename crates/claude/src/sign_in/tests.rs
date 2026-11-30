use agents::{HomeKind, Shown, plain};

use super::{
    SetupTokenOutput, TerminalLine, setup_token_code, setup_token_link, sign_in,
};

const AUTH_URL: &str = "https://claude.com/cai/oauth/authorize?response_type=code&code_challenge_method=S256&code_challenge=challenge&state=state&redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback";

#[test]
fn setup_token_publishes_the_first_party_manual_authorization_link() {
    let rendered = format!("Visit: \x1b[1m{AUTH_URL}\x1b[0m");
    assert!(setup_token_link(&rendered).is_some());
    assert!(
        setup_token_link(
            &AUTH_URL
                .replace("claude.com/cai", "claude.com@malicious.example/cai")
        )
        .is_none()
    );
    assert!(
        setup_token_link(
            &AUTH_URL.replace("platform.claude.com", "malicious.example")
        )
        .is_none()
    );
    assert!(
        setup_token_link(AUTH_URL.split("&state=").next().unwrap_or_default())
            .is_none()
    );
}

#[test]
fn setup_token_requires_success_and_accepts_only_terminal_text_as_code() {
    let mut output = SetupTokenOutput::default();
    let mut line = |text: &str| {
        TerminalLine::whole(format!("{text}\n").as_bytes())
            .and_then(|line| output.line(&line))
    };
    let printed = "\x1b[32msk-ant-oat01-synthetic-credential-000\x1b[0m";
    assert!(line(printed).is_none());
    assert!(
        line("Long-lived authentication token created successfully!").is_none()
    );
    assert!(line("sk-ant-oat01-partial").is_none());
    assert!(line(printed).is_some());
    assert!(setup_token_code(" code#state ").is_some());
    assert!(setup_token_code("code\rstate").is_none());
    assert!(setup_token_code("code\x1b[1m").is_none());
}

#[test]
fn a_terminal_line_is_only_read_once_it_ends() {
    assert_eq!(
        (
            TerminalLine::whole(b"sk-ant-oat01-partial"),
            TerminalLine::whole(b"Visit: link\r\n")
                .map(|line| String::from(line.text())),
        ),
        (None, Some(String::from("Visit: link\r\n")))
    );
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(plain).collect()
}

#[test]
fn the_link_is_read_from_what_the_cli_prints_and_a_code_goes_back() {
    let printed =
        lines(include_str!("../../../../fixtures/claude/sign-in.txt"));
    let flow = sign_in();
    assert_eq!(
        (
            flow.shown(&printed),
            flow.shown(printed.get(..1).unwrap_or_default()),
            flow.paste,
            flow.run,
        ),
        (
            Some(Shown {
                link: String::from(
                    "https://claude.com/cai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e&response_type=code&redirect_uri=https%3A%2F%2Fplatform.claude.com%2Foauth%2Fcode%2Fcallback&scope=org%3Acreate_api_key+user%3Aprofile+user%3Ainference+user%3Asessions%3Aclaude_code+user%3Amcp_servers+user%3Afile_upload+user%3Aplugins&code_challenge=CHALLENGE&code_challenge_method=S256&state=STATE"
                ),
                code: None,
            }),
            None,
            true,
            crate::login(HomeKind::Private),
        )
    );
}

#[test]
fn a_refused_code_says_so() {
    let refused = lines(include_str!(
        "../../../../fixtures/claude/sign-in-refused.txt"
    ));
    let flow = sign_in();
    assert_eq!(
        refused
            .iter()
            .find_map(|line| flow.failure(line))
            .map(String::from),
        Some(String::from(
            "Claude didn't accept that code. Sign in again to get a new one."
        ))
    );
}
