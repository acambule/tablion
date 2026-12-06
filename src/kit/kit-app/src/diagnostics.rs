//! What is left behind when something goes wrong: a log file and, after a panic, a report.
//!
//! * The log goes to `<state folder>/logs/<id>.<day>.log`, the last seven days stay. The level
//!   is `info`; the environment variable `RUST_LOG` changes it.
//! * A panic writes `<state folder>/crashes/crash-<time>.txt` with the message, the place and a
//!   backtrace, on any thread. The usual message on stderr is kept.

use std::backtrace::Backtrace;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::Identity;

/// How many log files and crash reports are kept.
const KEPT_LOGS: usize = 7;
const KEPT_REPORTS: usize = 20;

/// Keeps the log file writer alive. Dropping it writes what is still waiting.
pub(crate) struct Diagnostics {
    _guard: Option<WorkerGuard>,
}

pub(crate) fn init(identity: Identity) -> Diagnostics {
    kit_settings::set_app_id(identity.id);
    let state = kit_settings::state_dir();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let stderr = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    let file = state
        .as_deref()
        .and_then(|dir| file_writer(identity, &dir.join("logs")));
    let (file_layer, guard) = match file {
        Some((writer, guard)) => (
            Some(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(writer),
            ),
            Some(guard),
        ),
        None => (None, None),
    };
    // Initialized twice (a second window in a test): the first one stays.
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(stderr)
        .with(file_layer)
        .try_init();
    if let Some(dir) = state {
        install_panic_hook(identity, dir.join("crashes"));
    }
    Diagnostics { _guard: guard }
}

fn file_writer(
    identity: Identity,
    dir: &Path,
) -> Option<(tracing_appender::non_blocking::NonBlocking, WorkerGuard)> {
    // The appender looks for old files first and complains if the folder is not there yet.
    fs::create_dir_all(dir).ok()?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(identity.id)
        .filename_suffix("log")
        .max_log_files(KEPT_LOGS)
        .build(dir)
        .map_err(|e| eprintln!("log file: {e}"))
        .ok()?;
    Some(tracing_appender::non_blocking(appender))
}

fn install_panic_hook(identity: Identity, dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let place = info
            .location()
            .map_or_else(|| "unknown place".to_owned(), ToString::to_string);
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no message".to_owned());
        tracing::error!(thread = thread.name().unwrap_or("unnamed"), %place, "panic: {message}");
        let report = format!(
            "{} {}\nthread: {}\nplace: {place}\nmessage: {message}\n\n{}\n",
            identity.name,
            identity.version,
            thread.name().unwrap_or("unnamed"),
            Backtrace::force_capture()
        );
        if let Some(file) = write_report(&dir, &report) {
            eprintln!("A crash report was written to {}", file.display());
        }
        previous(info);
    }));
}

fn write_report(dir: &Path, text: &str) -> Option<PathBuf> {
    fs::create_dir_all(dir).ok()?;
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut file = dir.join(format!("crash-{seconds}.txt"));
    let mut n = 1;
    while file.exists() {
        file = dir.join(format!("crash-{seconds}-{n}.txt"));
        n += 1;
    }
    fs::write(&file, text).ok()?;
    prune(dir, "crash-", KEPT_REPORTS);
    Some(file)
}

/// Removes the oldest files with this name start, so that `keep` remain.
fn prune(dir: &Path, start: &str, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(start))
        })
        .collect();
    files.sort_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
    let surplus = files.len().saturating_sub(keep);
    for old in files.into_iter().take(surplus) {
        let _ = fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kit-diag-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_report_is_written_and_old_ones_are_removed() {
        let dir = temp("reports");
        let first = write_report(&dir, "one").unwrap();
        assert_eq!(fs::read_to_string(first).unwrap(), "one");
        for n in 0..KEPT_REPORTS + 5 {
            write_report(&dir, &n.to_string()).unwrap();
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), KEPT_REPORTS);
    }

    #[test]
    fn the_log_folder_is_made_before_the_appender_looks_into_it() {
        let dir = temp("logs").join("logs");
        let identity = Identity {
            id: "kit-diag-test",
            name: "Kit Diag Test",
            version: "0",
        };
        assert!(file_writer(identity, &dir).is_some());
        assert!(dir.is_dir());
    }

    #[test]
    fn two_reports_in_the_same_second_do_not_replace_each_other() {
        let dir = temp("same-second");
        let a = write_report(&dir, "a").unwrap();
        let b = write_report(&dir, "b").unwrap();
        assert_ne!(a, b);
    }
}
