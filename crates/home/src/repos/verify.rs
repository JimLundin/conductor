use alloc::collections::BTreeMap;
use core::fmt;

use super::Placed;
use crate::prelude::*;
use vcs::status::Checkout;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verify {
    pub project: String,
    pub profile: String,
    pub commit: String,
    pub package: String,
    pub standards: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verifying {
    Run(Verify),
    Unchecked(Reason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub passed: bool,
    pub out: String,
    pub err: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    NoLevelCheckout {
        project: String,
        default: Option<String>,
    },
    NobodyProvides {
        project: String,
        profile: String,
    },
    ProviderAbsent {
        project: String,
        profile: String,
        provider: String,
    },
    ProviderOff {
        provider: String,
        path: String,
        default: Option<String>,
    },
    Missing {
        verify: Verify,
        units: Vec<String>,
    },
    CheckFailed {
        project: String,
        profile: String,
        package: String,
        why: String,
    },
}

impl fmt::Display for Reason {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = |default: &Option<String>| {
            default.as_ref().map_or_else(
                || String::from("origin's default branch"),
                |branch| format!("origin/{branch}"),
            )
        };
        match self {
            Self::NoLevelCheckout { project, default } => writeln!(
                out,
                "{project}: no checkout clean at {}, so its recorded passes \
                 go unchecked",
                at(default)
            ),
            Self::NobodyProvides { project, profile } => writeln!(
                out,
                "{project}: nobody provides {profile}, so its recorded \
                 passes go unchecked"
            ),
            Self::ProviderAbsent {
                project,
                profile,
                provider,
            } => writeln!(
                out,
                "{project}: {provider} isn't checked out here, so its \
                 {profile} passes go unchecked"
            ),
            Self::ProviderOff {
                provider,
                path,
                default,
            } => writeln!(
                out,
                "{provider} at {path} isn't clean at {}; fix: bring it level \
                 with origin",
                at(default)
            ),
            Self::Missing { verify, units } => writeln!(
                out,
                "{}: no recorded `commit` pass for {} at {} ({}); fix: run \
                 `{}/check.sh commit {}` from {}",
                verify.project,
                verify.profile,
                verify.commit,
                units.join(", "),
                verify.profile,
                verify.package,
                verify.standards
            ),
            Self::CheckFailed {
                project,
                profile,
                package,
                why,
            } => writeln!(
                out,
                "{project}: {profile}/check.sh failed on {package}: {why}"
            ),
        }
    }
}

#[must_use]
pub fn asks(placed: &[Placed]) -> Vec<String> {
    placed
        .iter()
        .filter(|project| {
            !project.profiles.is_empty() || !project.provides.is_empty()
        })
        .flat_map(|project| project.checkouts.iter().cloned())
        .collect()
}

enum Provider<'a> {
    At(&'a str),
    Not(Reason),
}

#[must_use]
pub fn verifying(
    home: &str,
    placed: &[Placed],
    states: &BTreeMap<String, Option<Checkout>>,
    defaults: &BTreeMap<String, String>,
) -> Vec<Verifying> {
    let verified: Vec<&Placed> = placed
        .iter()
        .filter(|project| {
            !project.profiles.is_empty() && !project.checkouts.is_empty()
        })
        .collect();
    let off: Vec<Verifying> = providers(placed, &verified)
        .filter(|provider| level(provider, states, defaults).is_none())
        .map(|provider| {
            Verifying::Unchecked(Reason::ProviderOff {
                provider: provider.name.clone(),
                path: joined(
                    home,
                    provider
                        .checkouts
                        .first()
                        .map_or(super::HOME, String::as_str),
                ),
                default: default_of(provider, defaults),
            })
        })
        .collect();
    if !off.is_empty() {
        return off;
    }
    verified
        .into_iter()
        .flat_map(|project| {
            let name = &project.name;
            let Some((path, commit)) = level(project, states, defaults) else {
                return Vec::from([Verifying::Unchecked(
                    Reason::NoLevelCheckout {
                        project: name.clone(),
                        default: default_of(project, defaults),
                    },
                )]);
            };
            project
                .profiles
                .iter()
                .flat_map(|profile| {
                    match provider(placed, name, profile, states, defaults) {
                        Provider::Not(reason) => {
                            Vec::from([Verifying::Unchecked(reason)])
                        }
                        Provider::At(standards) => profile_runs(
                            project,
                            profile,
                            commit,
                            &joined(home, path),
                            &joined(home, standards),
                        ),
                    }
                })
                .collect()
        })
        .collect()
}

fn profile_runs(
    project: &Placed,
    profile: &str,
    commit: &str,
    checkout: &str,
    standards: &str,
) -> Vec<Verifying> {
    let run = |package| {
        Verifying::Run(Verify {
            project: project.name.clone(),
            profile: String::from(profile),
            commit: String::from(commit.get(..7).unwrap_or(commit)),
            package,
            standards: String::from(standards),
        })
    };
    project.profile_paths.get(profile).map_or_else(
        || Vec::from([run(String::from(checkout))]),
        |paths| {
            paths
                .iter()
                .map(|path| run(joined(checkout, path)))
                .collect()
        },
    )
}

fn level<'a>(
    project: &'a Placed,
    states: &'a BTreeMap<String, Option<Checkout>>,
    defaults: &BTreeMap<String, String>,
) -> Option<(&'a str, &'a str)> {
    project.checkouts.iter().find_map(|path| {
        let state = states.get(path)?.as_ref()?;
        state
            .is_level(defaults.get(path)?)
            .then_some((path.as_str(), state.commit.as_deref()?))
    })
}

fn default_of(
    project: &Placed,
    defaults: &BTreeMap<String, String>,
) -> Option<String> {
    project
        .checkouts
        .iter()
        .find_map(|path| defaults.get(path))
        .cloned()
}

fn providers<'a>(
    placed: &'a [Placed],
    verified: &[&Placed],
) -> impl Iterator<Item = &'a Placed> {
    let declared: Vec<String> = verified
        .iter()
        .flat_map(|project| project.profiles.iter().cloned())
        .collect();
    placed.iter().filter(move |project| {
        !project.checkouts.is_empty()
            && project.provides.iter().any(|name| declared.contains(name))
    })
}

fn provider<'a>(
    placed: &'a [Placed],
    project: &str,
    profile: &str,
    states: &'a BTreeMap<String, Option<Checkout>>,
    defaults: &BTreeMap<String, String>,
) -> Provider<'a> {
    let mut providing = placed
        .iter()
        .filter(|candidate| {
            candidate.provides.iter().any(|name| name == profile)
        })
        .peekable();
    let Some(first) = providing.peek().copied() else {
        return Provider::Not(Reason::NobodyProvides {
            project: String::from(project),
            profile: String::from(profile),
        });
    };
    providing
        .find_map(|candidate| level(candidate, states, defaults))
        .map_or_else(
            || {
                Provider::Not(Reason::ProviderAbsent {
                    project: String::from(project),
                    profile: String::from(profile),
                    provider: first.name.clone(),
                })
            },
            |(path, _)| Provider::At(path),
        )
}

fn joined(home: &str, path: &str) -> String {
    let top = home.trim_end_matches(['/', '\\']);
    let anywhere = path.starts_with(['/', '\\']) || path.get(1..2) == Some(":");
    match path {
        super::HOME => String::from(top),
        _ if anywhere => String::from(path),
        _ => format!("{top}/{path}"),
    }
}

fn failing(line: &str) -> Option<&str> {
    let mut words = line.split_whitespace();
    let unit = words.next()?;
    (words.next()? == "FAIL").then_some(unit)
}

fn missing(line: &str) -> Option<&str> {
    let mut fields = line.strip_prefix("missing ")?.split(' ');
    let (_scope, unit, key) = (fields.next()?, fields.next()?, fields.next()?);
    let keyed = key == "-"
        || (key.len() == 40
            && key.bytes().all(|byte| byte.is_ascii_hexdigit()));
    (keyed && fields.next().is_none()).then_some(unit)
}

#[must_use]
pub fn verdict(verify: &Verify, ran: &Ran) -> Option<Reason> {
    if ran.passed {
        return None;
    }
    let units = ran.out.lines().filter_map(missing).fold(
        Vec::new(),
        |mut units, unit| {
            if !units.iter().any(|named: &String| named == unit) {
                units.push(String::from(unit));
            }
            units
        },
    );
    let unexplained = |line: &&str| {
        failing(line)
            .is_some_and(|unit| !units.iter().any(|named| named == unit))
    };
    let first_failing = ran.out.lines().find(unexplained);
    if !units.is_empty() && first_failing.is_none() {
        return Some(Reason::Missing {
            verify: verify.clone(),
            units,
        });
    }
    let why = ran
        .err
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .or(first_failing)
        .unwrap_or("it exited without saying why");
    Some(Reason::CheckFailed {
        project: verify.project.clone(),
        profile: verify.profile.clone(),
        package: verify.package.clone(),
        why: String::from(why.trim_end()),
    })
}

#[cfg(test)]
mod tests;
