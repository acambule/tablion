use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use crate::tasks::{Event, TaskId, Wake};

/// The reason a task stopped early. A task returns `Err(Stop)`, usually through `?`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// [`Job::check`] saw a cancel request.
    Cancelled,
    /// The task gave up; the text is for the user.
    Failed(String),
}

impl Stop {
    pub fn failed(reason: impl fmt::Display) -> Self {
        Self::Failed(reason.to_string())
    }
}

impl From<std::io::Error> for Stop {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<String> for Stop {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}

impl From<&str> for Stop {
    fn from(reason: &str) -> Self {
        Self::Failed(reason.to_owned())
    }
}

/// What the window and the worker share about one task.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) cancelled: AtomicBool,
    /// The deadline passed: the window has been told, nothing more is wanted from the task.
    pub(crate) detached: AtomicBool,
    pub(crate) finished: AtomicBool,
    /// The latest progress that the window has not seen yet.
    pub(crate) progress: Mutex<Option<(u64, Option<u64>)>>,
}

impl State {
    pub(crate) fn stop_wanted(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed) || self.detached.load(Ordering::Relaxed)
    }
}

/// What a task gets to talk to the window.
pub struct Job<M> {
    pub(crate) id: TaskId,
    pub(crate) state: Arc<State>,
    pub(crate) events: Sender<Event<M>>,
    pub(crate) wake: Wake,
}

impl<M> Job<M> {
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// Whether the task is to stop: cancelled, or its deadline has passed.
    pub fn is_cancelled(&self) -> bool {
        self.state.stop_wanted()
    }

    /// `Err(Stop::Cancelled)` if the task is to stop. Call it between small steps and use `?`.
    pub fn check(&self) -> Result<(), Stop> {
        if self.is_cancelled() {
            Err(Stop::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Hands a result or a batch of results to the window. Dropped once the task is to stop.
    /// Send batches: every message waits in memory until the window has read it.
    pub fn send(&self, message: M) {
        if self.is_cancelled() {
            return;
        }
        if self
            .events
            .send(Event::Message {
                id: self.id,
                message,
            })
            .is_ok()
        {
            (self.wake)();
        }
    }

    /// Reports how far the task is. `total` is `None` while unknown. Only the latest value
    /// counts, so this is cheap enough to call often.
    pub fn progress(&self, done: u64, total: Option<u64>) {
        if self.is_cancelled() {
            return;
        }
        if let Ok(mut slot) = self.state.progress.lock() {
            *slot = Some((done, total));
        }
        (self.wake)();
    }
}
