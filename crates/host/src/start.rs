use alloc::format;

use agents::Configuration;

use agents::{ModelId, Models, Provider};

use crate::Note;
use crate::prelude::*;
use crate::registry::{Launcher, OwnSignIn, offered};

pub fn provider(
    name: &str,
    providers: &[Provider],
) -> Result<Provider, String> {
    providers
        .iter()
        .find(|provider| provider.name() == name)
        .cloned()
        .ok_or_else(|| {
            let names: Vec<&str> =
                providers.iter().map(Provider::name).collect();
            format!(
                "no provider is called {name:?}; the providers are {}",
                names.join(", ")
            )
        })
}

pub fn setting(
    text: &str,
    providers: &[Provider],
) -> Result<(Provider, String), String> {
    let (name, value) = text
        .split_once('=')
        .ok_or_else(|| format!("{text:?} is not <provider>=<value>"))?;
    Ok((provider(name, providers)?, String::from(value)))
}

#[derive(Debug)]
pub enum Next<CliPath, Starter> {
    Install(Installing),
    Probe(CliPath, Probing),
    CheckSignIn(CliPath, Checking<Starter>),
    Configure(Configuring<Starter>),
    Done(Launcher<Starter>, Vec<Note>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
}

#[must_use]
pub fn start<CliPath, Starter>(
    name: &str,
    given: Option<CliPath>,
    chosen: Option<String>,
) -> Next<CliPath, Starter> {
    match given {
        Some(path) => Next::Probe(
            path,
            Probing {
                pinned: false,
                chosen,
            },
        ),
        None => Next::Install(Installing {
            name: String::from(name),
            chosen,
        }),
    }
}

fn succeeded(code: Option<i32>) -> bool {
    code == Some(0)
}

#[derive(Debug)]
pub struct Installing {
    name: String,
    chosen: Option<String>,
}

impl Installing {
    #[must_use]
    pub fn installed<CliPath, Starter>(
        self,
        path: Result<CliPath, String>,
    ) -> Next<CliPath, Starter> {
        match path {
            Ok(installed) => Next::Probe(
                installed,
                Probing {
                    pinned: true,
                    chosen: self.chosen,
                },
            ),
            Err(err) => unavailable(format!(
                "installing the pinned {}: {err}",
                self.name
            )),
        }
    }
}

#[derive(Debug)]
pub struct Probing {
    pinned: bool,
    chosen: Option<String>,
}

impl Probing {
    #[must_use]
    pub fn probed<CliPath, Starter>(
        self,
        path: CliPath,
        start: Starter,
        program: String,
        ran: Result<Output, String>,
    ) -> Next<CliPath, Starter> {
        let version = match ran {
            Ok(output) if succeeded(output.code) => {
                String::from(output.stdout.trim())
            }
            Ok(output) => {
                return unavailable(format!(
                    "{program} --version exited with {:?}",
                    output.code
                ));
            }
            Err(err) => {
                return unavailable(format!("{program} does not run: {err}"));
            }
        };
        let cli = Cli {
            path: program,
            version,
            start,
            chosen: self.chosen,
        };
        if self.pinned {
            Next::CheckSignIn(path, Checking { cli })
        } else {
            Next::Configure(Configuring {
                cli,
                own: OwnSignIn::Unmanaged,
            })
        }
    }
}

#[derive(Debug)]
struct Cli<Starter> {
    path: String,
    version: String,
    start: Starter,
    chosen: Option<String>,
}

#[derive(Debug)]
pub struct Checking<Starter> {
    cli: Cli<Starter>,
}

impl<Starter> Checking<Starter> {
    #[must_use]
    pub fn checked<CliPath>(
        self,
        code: &Result<Option<i32>, String>,
    ) -> Next<CliPath, Starter> {
        let own = match code {
            Ok(exit) if succeeded(*exit) => OwnSignIn::SignedIn,
            Ok(_) | Err(_) => OwnSignIn::Missing,
        };
        Next::Configure(Configuring { cli: self.cli, own })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Boot,
    Change,
}

#[derive(Debug)]
pub struct Configuring<Starter> {
    cli: Cli<Starter>,
    own: OwnSignIn,
}

impl<Starter> Configuring<Starter> {
    #[must_use]
    pub const fn instance(&self) -> &Starter {
        &self.cli.start
    }

    #[must_use]
    pub fn configured<CliPath>(
        self,
        result: Result<Configuration, String>,
        mode: Mode,
    ) -> Next<CliPath, Starter> {
        let Self { cli, own } = self;
        let chosen = cli.chosen.map(ModelId);
        let mut notes = Vec::new();
        let models = result
            .map_err(|reason| {
                format!("{} refused the stored credential: {reason}", cli.path)
            })
            .and_then(|mut config| {
                if mode == Mode::Boot
                    && let Err(reason) = config.models
                {
                    notes.push(Note::NoModels { reason });
                    config.models = Ok(Models::none());
                }
                offered(config, chosen.as_ref())
            });
        notes.push(match &models {
            Ok(list) => Note::Ready {
                path: cli.path,
                version: cli.version,
                own,
                models: list.choices.len(),
            },
            Err(reason) => Note::Unavailable {
                reason: reason.clone(),
            },
        });
        Next::Done(
            Launcher::Running {
                start: cli.start,
                own,
                chosen,
                models,
            },
            notes,
        )
    }
}

fn unavailable<CliPath, Starter>(reason: String) -> Next<CliPath, Starter> {
    let note = Note::Unavailable {
        reason: reason.clone(),
    };
    Next::Done(Launcher::Unavailable(reason), Vec::from([note]))
}

#[cfg(test)]
mod tests;
