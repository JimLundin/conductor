use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;

use super::Placed;
use crate::prelude::*;
use serde::Deserialize;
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
    pub exit: Option<i32>,
    pub out: Vec<u8>,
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

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum PlanStatus {
    Proven,
    Missing,
    Error,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum MissingPass {
    At {
        scope: String,
        unit: String,
        key: String,
    },
}

impl MissingPass {
    fn unit(&self) -> &str {
        let Self::At { unit, .. } = self;
        unit
    }

    fn valid(&self) -> bool {
        let Self::At { scope, unit, key } = self;
        let mut name = unit.bytes();
        !scope.is_empty()
            && name.next().is_some_and(|byte| byte.is_ascii_lowercase())
            && name.all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || byte == b'-'
            })
            && (key == "-"
                || (key.len() == 40
                    && key.bytes().all(|byte| byte.is_ascii_hexdigit())))
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Plan {
    Report {
        status: PlanStatus,
        missing: Vec<MissingPass>,
        checks: Vec<String>,
        suites: Vec<String>,
    },
}

impl Plan {
    fn agrees_with(&self, exit: Option<i32>) -> bool {
        let Self::Report {
            status,
            missing,
            checks,
            suites,
        } = self;
        match (status, exit) {
            (PlanStatus::Proven, Some(0)) | (PlanStatus::Error, Some(2)) => {
                missing.is_empty() && checks.is_empty() && suites.is_empty()
            }
            (PlanStatus::Missing, Some(1)) => {
                let selected: BTreeSet<_> =
                    checks.iter().chain(suites).map(String::as_str).collect();
                let units: BTreeSet<_> =
                    missing.iter().map(MissingPass::unit).collect();
                !units.is_empty()
                    && selected == units
                    && missing.iter().all(MissingPass::valid)
            }
            _ => false,
        }
    }
}

fn units(missing: &[MissingPass]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    missing
        .iter()
        .map(MissingPass::unit)
        .filter(|unit| seen.insert(*unit))
        .map(String::from)
        .collect()
}

#[must_use]
pub fn verdict(verify: &Verify, ran: &Ran) -> Option<Reason> {
    let plan: Option<Plan> = serde_json::from_slice(&ran.out)
        .ok()
        .filter(|plan: &Plan| plan.agrees_with(ran.exit));
    let diagnostic = ran.err.trim();
    let why = match plan {
        Some(Plan::Report {
            status: PlanStatus::Proven,
            ..
        }) => return None,
        Some(Plan::Report {
            status: PlanStatus::Missing,
            missing,
            ..
        }) => {
            return Some(Reason::Missing {
                verify: verify.clone(),
                units: units(&missing),
            });
        }
        Some(_) if diagnostic.is_empty() => {
            String::from("it exited without saying why")
        }
        Some(_) => String::from(diagnostic),
        None if diagnostic.is_empty() => {
            String::from("invalid verification plan")
        }
        None => format!("invalid verification plan\n{diagnostic}"),
    };
    Some(Reason::CheckFailed {
        project: verify.project.clone(),
        profile: verify.profile.clone(),
        package: verify.package.clone(),
        why,
    })
}

#[cfg(test)]
mod tests;
