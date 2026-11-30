use alloc::collections::BTreeSet;

use agents::{Effort, ModelChoice, ModelId, Models, Provider};

use super::{Mode, Next, Output, setting, start};
use crate::Note;
use crate::registry::{Launcher, OwnSignIn};

type Step = Next<&'static str, &'static str>;

#[test]
fn a_setting_names_one_of_the_hosts_providers_before_the_first_equals_sign() {
    let providers = [Provider::new("claude"), Provider::new("codex")];
    assert_eq!(
        ["codex=a=b", "claude=", "claude", "gemini=pro"]
            .map(|text| setting(text, &providers)),
        [
            Ok((Provider::new("codex"), String::from("a=b"))),
            Ok((Provider::new("claude"), String::new())),
            Err(String::from(r#""claude" is not <provider>=<value>"#)),
            Err(String::from(
                r#"no provider is called "gemini"; the providers are claude, codex"#
            )),
        ]
    );
}

fn ran(code: i32) -> Output {
    Output {
        code: Some(code),
        stdout: String::from("1.2.3 (Claude Code)\n"),
    }
}

fn listed() -> Models {
    Models {
        default: Some(ModelId(String::from("opus"))),
        choices: Vec::from([ModelChoice {
            id: ModelId(String::from("opus")),
            name: String::from("Opus"),
            description: String::new(),
            efforts: BTreeSet::from([Effort::High]),
        }]),
    }
}

struct Probes {
    installed: Result<&'static str, String>,
    version: Result<Output, String>,
    check: Result<Option<i32>, String>,
    named: Result<Option<ModelId>, String>,
    models: Result<Models, String>,
}

fn probes() -> Probes {
    Probes {
        installed: Ok("/pinned"),
        version: Ok(ran(0)),
        check: Ok(Some(0)),
        named: Ok(Some(ModelId(String::from("named")))),
        models: Ok(listed()),
    }
}

fn walk(
    given: Option<&'static str>,
    probes: &Probes,
) -> (Vec<&'static str>, Launcher<&'static str>, Vec<Note>) {
    let mut seen = Vec::new();
    let mut next: Step = start("claude", given, Some(String::from("haiku")));
    loop {
        next = match next {
            Next::Install(installing) => {
                seen.push("install");
                installing.installed(probes.installed.clone())
            }
            Next::Probe(path, probing) => {
                seen.push(path);
                probing.probed(
                    path,
                    "start",
                    String::from(path),
                    probes.version.clone(),
                )
            }
            Next::CheckSignIn(_, checking) => {
                seen.push("check");
                checking.checked(&probes.check)
            }
            Next::Configure(listing) => {
                seen.push(listing.instance());
                listing.configured(
                    probes.named.clone().map(|named| agents::Configuration {
                        named,
                        models: probes.models.clone(),
                    }),
                    Mode::Boot,
                )
            }
            Next::Done(launcher, notes) => break (seen, launcher, notes),
        }
    }
}

fn ready(own: OwnSignIn, mut listed: Models) -> Launcher<&'static str> {
    listed.default = Some(ModelId(String::from("named")));
    Launcher::Running {
        start: "start",
        own,
        chosen: Some(ModelId(String::from("haiku"))),
        models: Ok(listed),
    }
}

#[test]
fn a_given_cli_runs_as_it_is_signed_in() {
    assert_eq!(
        walk(Some("/given"), &probes()),
        (
            Vec::from(["/given", "start"]),
            ready(OwnSignIn::Unmanaged, listed()),
            Vec::from([Note::Ready {
                path: String::from("/given"),
                version: String::from("1.2.3 (Claude Code)"),
                own: OwnSignIn::Unmanaged,
                models: 1,
            }]),
        )
    );
}

#[test]
fn a_pinned_cli_is_installed_and_signs_in_if_its_home_passes_the_check() {
    let pinned = |check| {
        let (seen, launcher, _) = walk(None, &Probes { check, ..probes() });
        (seen, launcher)
    };
    let steps = Vec::from(["install", "/pinned", "check", "start"]);
    assert_eq!(
        [
            pinned(Ok(Some(0))),
            pinned(Ok(Some(1))),
            pinned(Ok(None)),
            pinned(Err(String::from("timed out"))),
        ],
        [
            (steps.clone(), ready(OwnSignIn::SignedIn, listed())),
            (steps.clone(), ready(OwnSignIn::Missing, listed())),
            (steps.clone(), ready(OwnSignIn::Missing, listed())),
            (steps, ready(OwnSignIn::Missing, listed())),
        ]
    );
}

#[test]
fn agents_that_refuse_the_stored_credential_are_unavailable() {
    let (_, launcher, _) = walk(
        Some("/given"),
        &Probes {
            named: Err(String::from("bad key")),
            ..probes()
        },
    );
    assert_eq!(
        launcher,
        Launcher::Running {
            start: "start",
            own: OwnSignIn::Unmanaged,
            chosen: Some(ModelId(String::from("haiku"))),
            models: Err(String::from(
                "/given refused the stored credential: bad key"
            )),
        }
    );
}

#[test]
fn a_cli_that_lists_nothing_offers_only_the_defaults() {
    let (_, launcher, notes) = walk(
        Some("/given"),
        &Probes {
            models: Err(String::from("not signed in")),
            ..probes()
        },
    );
    assert_eq!(
        (launcher, notes),
        (
            ready(OwnSignIn::Unmanaged, Models::none()),
            Vec::from([
                Note::NoModels {
                    reason: String::from("not signed in")
                },
                Note::Ready {
                    path: String::from("/given"),
                    version: String::from("1.2.3 (Claude Code)"),
                    own: OwnSignIn::Unmanaged,
                    models: 0,
                },
            ])
        )
    );
}

#[test]
fn a_cli_that_does_not_install_or_run_is_unavailable() {
    let unavailable = |installed, version| {
        let (seen, launcher, notes) = walk(
            None,
            &Probes {
                installed,
                version,
                ..probes()
            },
        );
        (seen.len(), launcher, notes)
    };
    let after = |steps: usize, reason: &str| {
        (
            steps,
            Launcher::Unavailable(String::from(reason)),
            Vec::from([Note::Unavailable {
                reason: String::from(reason),
            }]),
        )
    };
    assert_eq!(
        [
            unavailable(Err(String::from("offline")), Ok(ran(0))),
            unavailable(Ok("/pinned"), Ok(ran(2))),
            unavailable(Ok("/pinned"), Err(String::from("no such file"))),
        ],
        [
            after(1, "installing the pinned claude: offline"),
            after(2, "/pinned --version exited with Some(2)"),
            after(2, "/pinned does not run: no such file"),
        ]
    );
}
