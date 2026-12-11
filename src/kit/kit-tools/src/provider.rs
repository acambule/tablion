use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::Config;

/// A program that carries out some capabilities.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Provider {
    /// Stable name used in the choices (`ark`).
    pub id: String,
    /// What the user reads.
    #[serde(default)]
    pub name: String,
    /// The program that has to be installed (a name looked up in `PATH`, or a path).
    #[serde(default)]
    pub program: String,
    /// Capability to command: a list of arguments with `{placeholders}`.
    #[serde(default)]
    pub commands: BTreeMap<String, Vec<String>>,
}

/// Where a provider of the registry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Brought by the application, as it is.
    Builtin,
    /// Brought by the application, with commands changed by the user.
    Changed,
    /// Made by the user.
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderInfo {
    pub provider: Provider,
    pub origin: Origin,
}

/// The providers (built-in first, then the user's own) and what the user chose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registry {
    providers: Vec<ProviderInfo>,
    choices: BTreeMap<String, String>,
}

/// The command that is to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub provider: String,
    pub name: String,
    pub template: Vec<String>,
}

/// Which provider serves a capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Ready(Chosen),
    /// The user chose a provider whose program is not installed.
    NotInstalled {
        provider: String,
        program: String,
    },
    /// No provider offers the capability, or none of them is installed.
    NoProvider,
}

impl Registry {
    /// `builtin` are the providers of the application; `config` is what the user changed. A
    /// provider of the user with the id of a built-in one changes its commands (and name and
    /// program, if given); any other becomes a provider of its own.
    pub fn new(builtin: Vec<Provider>, config: &Config) -> Self {
        let mut providers: Vec<ProviderInfo> = builtin
            .into_iter()
            .map(|provider| ProviderInfo {
                provider,
                origin: Origin::Builtin,
            })
            .collect();
        for user in &config.providers {
            match providers.iter_mut().find(|p| p.provider.id == user.id) {
                Some(known) => {
                    if !user.name.is_empty() {
                        known.provider.name.clone_from(&user.name);
                    }
                    if !user.program.is_empty() {
                        known.provider.program.clone_from(&user.program);
                    }
                    for (capability, command) in &user.commands {
                        known
                            .provider
                            .commands
                            .insert(capability.clone(), command.clone());
                    }
                    known.origin = Origin::Changed;
                }
                None => providers.push(ProviderInfo {
                    provider: user.clone(),
                    origin: Origin::Custom,
                }),
            }
        }
        Self {
            providers,
            choices: config.choices.clone(),
        }
    }

    pub fn providers(&self) -> &[ProviderInfo] {
        &self.providers
    }

    /// The providers that have a command for `capability`.
    pub fn offering<'a>(&'a self, capability: &'a str) -> impl Iterator<Item = &'a ProviderInfo> {
        self.providers
            .iter()
            .filter(move |p| p.provider.commands.contains_key(capability))
    }

    /// The id the user chose for the capability; `None` means "the first one that is installed".
    pub fn choice(&self, capability: &str) -> Option<&str> {
        self.choices.get(capability).map(String::as_str)
    }

    /// Decides which command serves `capability`. `installed` tells whether a program exists
    /// (it asks the file system, so call this from a task).
    pub fn resolve(&self, capability: &str, installed: &dyn Fn(&str) -> bool) -> Resolution {
        let chosen = self
            .choice(capability)
            .and_then(|id| self.offering(capability).find(|p| p.provider.id == id));
        let ready = |info: &ProviderInfo| {
            info.provider
                .commands
                .get(capability)
                .map(|template| Chosen {
                    provider: info.provider.id.clone(),
                    name: if info.provider.name.is_empty() {
                        info.provider.id.clone()
                    } else {
                        info.provider.name.clone()
                    },
                    template: template.clone(),
                })
        };
        if let Some(info) = chosen {
            return if installed(&info.provider.program) {
                ready(info).map_or(Resolution::NoProvider, Resolution::Ready)
            } else {
                Resolution::NotInstalled {
                    provider: info.provider.id.clone(),
                    program: info.provider.program.clone(),
                }
            };
        }
        self.offering(capability)
            .find(|info| installed(&info.provider.program))
            .and_then(ready)
            .map_or(Resolution::NoProvider, Resolution::Ready)
    }
}
