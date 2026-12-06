use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::job::{Job, State, Stop};
use crate::tasks::TaskId;

pub(crate) type Work<M> = Box<dyn FnOnce(&Job<M>) -> Result<(), Stop> + Send>;

pub(crate) struct Queued<M> {
    pub(crate) id: TaskId,
    pub(crate) state: Arc<State>,
    pub(crate) work: Work<M>,
    pub(crate) deadline: Option<Duration>,
}

pub(crate) struct LaneState<M> {
    pub(crate) queue: VecDeque<Queued<M>>,
    /// Worker threads that are alive.
    pub(crate) workers: usize,
    pub(crate) idle: usize,
    /// Workers that ran out of time and have not come back.
    pub(crate) stuck: usize,
    pub(crate) closing: bool,
}

/// A group of workers. Work in one lane never takes workers away from another.
pub(crate) struct Lane<M> {
    pub(crate) name: String,
    pub(crate) limit: usize,
    pub(crate) state: Mutex<LaneState<M>>,
    pub(crate) wake: Condvar,
}

impl<M> Lane<M> {
    pub(crate) fn new(name: &str, limit: usize) -> Self {
        Self {
            name: name.to_owned(),
            limit: limit.max(1),
            state: Mutex::new(LaneState {
                queue: VecDeque::new(),
                workers: 0,
                idle: 0,
                stuck: 0,
                closing: false,
            }),
            wake: Condvar::new(),
        }
    }
}
