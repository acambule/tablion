//! Abort and pause of a job, and what the engine needs from whoever listens to it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::protocol::{ConflictQuery, Event, FailureChoice, FailureQuery, Resolution};

/// Abort and pause of one job (rule R10). Shared between the job and whoever controls it.
#[derive(Debug, Default)]
pub struct Control {
    cancelled: AtomicBool,
    paused: Mutex<bool>,
    wake: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic in another thread must not stop the abort of this job.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Control {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.wake.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn pause(&self) {
        *lock(&self.paused) = true;
    }

    pub fn resume(&self) {
        *lock(&self.paused) = false;
        self.wake.notify_all();
    }

    pub fn is_paused(&self) -> bool {
        *lock(&self.paused)
    }

    /// Blocks while paused. Returns `true` if the job was cancelled meanwhile. Wakes up every
    /// 100 ms as well, so that nothing waits for ever.
    pub(crate) fn wait_while_paused(&self) -> bool {
        let mut paused = lock(&self.paused);
        while *paused && !self.is_cancelled() {
            paused = self
                .wake
                .wait_timeout(paused, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        self.is_cancelled()
    }
}

/// Whoever listens to a job: gets the events and answers the questions.
pub trait Host {
    fn event(&mut self, event: Event);

    /// A name is taken. The answer and whether it holds for the following conflicts too;
    /// `None` cancels the job.
    fn conflict(&mut self, query: ConflictQuery) -> Option<(Resolution, bool)>;

    /// An entry failed. `None` cancels the job.
    fn failure(&mut self, query: FailureQuery) -> Option<(FailureChoice, bool)>;
}

/// A listener that only collects the events and answers no question: a job that needs an
/// answer is cancelled. For jobs with fixed policies, and for tests.
#[derive(Debug, Default)]
pub struct Collect {
    pub events: Vec<Event>,
}

impl Host for Collect {
    fn event(&mut self, event: Event) {
        self.events.push(event);
    }

    fn conflict(&mut self, _query: ConflictQuery) -> Option<(Resolution, bool)> {
        None
    }

    fn failure(&mut self, _query: FailureQuery) -> Option<(FailureChoice, bool)> {
        None
    }
}
