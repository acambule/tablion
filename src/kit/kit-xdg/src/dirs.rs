use std::env;
use std::path::PathBuf;

/// The places where the desktop keeps its data and settings, most important first.
#[derive(Clone, Debug, Default)]
pub struct Dirs {
    /// `…/share` directories (`mime/`, `applications/` below them).
    pub data: Vec<PathBuf>,
    /// Directories with `mimeapps.list`.
    pub config: Vec<PathBuf>,
    /// Languages to prefer for names, e.g. `["de_DE", "de"]`.
    pub languages: Vec<String>,
}

impl Dirs {
    /// The directories of the running system.
    pub fn from_env() -> Self {
        let home = env::var_os("HOME").map(PathBuf::from);
        let var = |name: &str| {
            env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let list = |name: &str, default: &str| -> Vec<PathBuf> {
            let value = env::var_os(name).filter(|v| !v.is_empty());
            match value {
                Some(v) => env::split_paths(&v).filter(|p| p.is_absolute()).collect(),
                None => default.split(':').map(PathBuf::from).collect(),
            }
        };
        let mut data = Vec::new();
        data.extend(var("XDG_DATA_HOME").or_else(|| home.as_ref().map(|h| h.join(".local/share"))));
        data.extend(list("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
        let mut config = Vec::new();
        config.extend(var("XDG_CONFIG_HOME").or_else(|| home.as_ref().map(|h| h.join(".config"))));
        config.extend(list("XDG_CONFIG_DIRS", "/etc/xdg"));
        // `mimeapps.list` is also allowed in the data directories (deprecated place).
        let mut languages = Vec::new();
        let lang = env::var("LC_MESSAGES")
            .or_else(|_| env::var("LANGUAGE"))
            .or_else(|_| env::var("LANG"))
            .unwrap_or_default();
        for part in lang.split(':') {
            let base = part.split('.').next().unwrap_or("");
            if base.is_empty() || base == "C" || base == "POSIX" {
                continue;
            }
            languages.push(base.to_owned());
            if let Some(short) = base.split('_').next()
                && short != base
            {
                languages.push(short.to_owned());
            }
        }
        Self {
            data,
            config,
            languages,
        }
    }
}
