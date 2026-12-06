use std::time::{Duration, Instant};

/// After this long without a change, a changed state is saved.
const QUIET: Duration = Duration::from_millis(800);
/// A state that keeps changing is saved at least this often.
const AT_MOST: Duration = Duration::from_secs(8);

/// Decides when the state is saved: soon after the changes stop, and never later than a few
/// seconds after the first change. Keeps no time of its own; the caller passes `now`.
#[derive(Debug, Default)]
pub struct SaveClock {
    first: Option<Instant>,
    last: Option<Instant>,
}

impl SaveClock {
    /// Something worth saving changed.
    pub fn mark(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    pub fn dirty(&self) -> bool {
        self.first.is_some()
    }

    /// Whether to save now.
    pub fn due(&self, now: Instant) -> bool {
        match (self.first, self.last) {
            (Some(first), Some(last)) => {
                now.duration_since(last) >= QUIET || now.duration_since(first) >= AT_MOST
            }
            _ => false,
        }
    }

    /// The state was handed to be saved.
    pub fn saved(&mut self) {
        self.first = None;
        self.last = None;
    }

    /// How long until the clock may be due, for waking the window up.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        let (first, last) = (self.first?, self.last?);
        let by_quiet = (last + QUIET).saturating_duration_since(now);
        let by_limit = (first + AT_MOST).saturating_duration_since(now);
        Some(by_quiet.min(by_limit))
    }
}
