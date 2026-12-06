use std::ops::Not as _;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// The technical name of the application; it decides the folder names. See [`set_app_id`].
static APP_ID: OnceLock<&'static str> = OnceLock::new();

/// Sets the technical name of the application (for example `note-app`). Call it once at start-up,
/// before any folder is asked for; later calls have no effect.
pub fn set_app_id(id: &'static str) {
    let _ = APP_ID.set(id);
}

/// The technical name of the application, `app` while none is set.
pub fn app_id() -> &'static str {
    APP_ID.get().copied().unwrap_or("app")
}

/// Name of the folder with project files inside a project folder: `.<app id>`.
pub fn project_dir_name() -> String {
    format!(".{}", app_id())
}

/// The folder of the user settings: `$XDG_CONFIG_HOME/<app id>` or `~/.config/<app id>`.
pub fn config_dir() -> Option<PathBuf> {
    base_dir("XDG_CONFIG_HOME", ".config").map(|base| base.join(app_id()))
}

/// The folder of the session: `$XDG_DATA_HOME/<app id>` or `~/.local/share/<app id>`.
pub fn data_dir() -> Option<PathBuf> {
    base_dir("XDG_DATA_HOME", ".local/share").map(|base| base.join(app_id()))
}

/// The folder of logs and crash reports: `$XDG_STATE_HOME/<app id>` or
/// `~/.local/state/<app id>`.
pub fn state_dir() -> Option<PathBuf> {
    base_dir("XDG_STATE_HOME", ".local/state").map(|base| base.join(app_id()))
}

fn base_dir(variable: &str, below_home: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(below_home)))
}

/// File with the user settings inside the config folder (`~/.config/<app id>/`).
pub fn user_settings_path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

/// File with the project settings (meant to be committed to the project's version control).
pub fn project_settings_path(project_root: &Path) -> PathBuf {
    project_root.join(project_dir_name()).join("settings.json")
}

/// What makes a folder a project folder besides the `.<app id>` folder: `*.ext` or an exact
/// file name. Other crates register them at startup.
static ROOT_MARKERS: RwLock<Vec<&'static str>> = RwLock::new(Vec::new());

/// Registers additional project root markers (`*.ext` patterns or exact file names).
pub fn register_root_markers(markers: &[&'static str]) {
    let mut all = ROOT_MARKERS.write().expect("root markers");
    for m in markers {
        if !all.contains(m) {
            all.push(m);
        }
    }
}

fn marker_matches(marker: &str, file_name: &str) -> bool {
    match marker.strip_prefix("*.") {
        Some(ext) => Path::new(file_name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext)),
        None => file_name == marker,
    }
}

/// Finds the project folder for a file or folder: the nearest enclosing folder that contains an
/// `.<app id>` folder or a registered marker. `None` if there is none.
pub fn find_project_root(start: &Path) -> Option<PathBuf> {
    let mut dir = if start.is_dir() {
        start
    } else {
        start.parent()?
    };
    for _ in 0..24 {
        if is_project_root(dir) {
            return Some(dir.to_owned());
        }
        dir = dir.parent()?;
    }
    None
}

fn is_project_root(dir: &Path) -> bool {
    if dir.join(project_dir_name()).is_dir() {
        return true;
    }
    let markers = ROOT_MARKERS.read().expect("root markers");
    markers.is_empty().not()
        && std::fs::read_dir(dir).is_ok_and(|rd| {
            rd.filter_map(Result::ok).any(|e| {
                let p = e.path();
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| markers.iter().any(|m| marker_matches(m, n)))
            })
        })
}
