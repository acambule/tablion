use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::job::{Job, State, Stop};
use crate::lane::{Lane, Queued, Work};

/// Wakes the window up. In egui: `Arc::new(move || ctx.request_repaint())`.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Workers of a lane that has not been set up with [`Tasks::lane`].
const DEFAULT_WORKERS: usize = 4;

/// How many stuck workers a lane puts up with before it turns new tasks down.
const MAX_STUCK: usize = 3;

/// How long an idle worker waits for work before its thread ends.
const IDLE_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(u64);

/// How a task ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Cancelled,
    /// The task gave up; the text is for the user.
    Failed(String),
    /// The task panicked; the text is the panic message. The worker is fine.
    Panicked(String),
    /// The deadline passed. The task may still be running on its thread, but its results are
    /// not wanted any more.
    TimedOut,
    /// The task did not start: the lane is clogged by stuck workers, or shut down.
    Rejected(String),
}

/// What the window learns about its tasks.
#[derive(Debug, PartialEq)]
pub enum Event<M> {
    Message {
        id: TaskId,
        message: M,
    },
    Progress {
        id: TaskId,
        done: u64,
        total: Option<u64>,
    },
    /// Always the last event of a task.
    Finished {
        id: TaskId,
        outcome: Outcome,
    },
}

/// Where and how a task runs.
#[derive(Clone, Debug)]
pub struct Spec {
    /// The lane: tasks that can hang for the same reason (one mount point) share one.
    pub lane: String,
    /// The most time the task may run, counted from its start.
    pub deadline: Option<Duration>,
}

impl Spec {
    pub fn lane(name: impl Into<String>) -> Self {
        Self {
            lane: name.into(),
            deadline: None,
        }
    }

    pub fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = Some(deadline);
        self
    }
}

impl Default for Spec {
    fn default() -> Self {
        Self::lane("default")
    }
}

/// The window's hold on a task.
#[derive(Clone)]
pub struct TaskHandle {
    id: TaskId,
    state: Arc<State>,
}

impl TaskHandle {
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// Asks the task to stop. A task that has not started never starts.
    pub fn cancel(&self) {
        self.state
            .cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn is_finished(&self) -> bool {
        self.state
            .finished
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

struct Running {
    started: Instant,
    deadline: Option<Duration>,
    state: Arc<State>,
    lane: Arc<LaneOf>,
}

type LaneOf = dyn LaneControl;

/// What the deadline check needs of a lane, whatever its message type.
trait LaneControl: Send + Sync {
    fn note_stuck(&self);
}

impl<M: Send + 'static> LaneControl for Lane<M> {
    fn note_stuck(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.stuck += 1;
            // The stuck worker is lost for new work: a replacement may start.
            self.wake.notify_one();
        }
    }
}

struct Shared<M> {
    events: Sender<Event<M>>,
    wake: Wake,
    lanes: Mutex<HashMap<String, Arc<Lane<M>>>>,
    running: Mutex<HashMap<TaskId, Running>>,
    next: AtomicU64,
}

/// The tasks of one window.
pub struct Tasks<M: Send + 'static> {
    shared: Arc<Shared<M>>,
    events: Receiver<Event<M>>,
}

impl<M: Send + 'static> Tasks<M> {
    pub fn new(wake: Wake) -> Self {
        let (tx, rx) = channel();
        Self {
            shared: Arc::new(Shared {
                events: tx,
                wake,
                lanes: Mutex::new(HashMap::new()),
                running: Mutex::new(HashMap::new()),
                next: AtomicU64::new(1),
            }),
            events: rx,
        }
    }

    /// Sets how many workers a lane has. Without it a lane has four.
    pub fn lane(&self, name: &str, workers: usize) {
        if let Ok(mut lanes) = self.shared.lanes.lock() {
            lanes
                .entry(name.to_owned())
                .or_insert_with(|| Arc::new(Lane::new(name, workers)));
        }
    }

    /// Starts a task. It never blocks; the outcome arrives through [`Tasks::poll`].
    pub fn spawn<F>(&self, spec: Spec, work: F) -> TaskHandle
    where
        F: FnOnce(&Job<M>) -> Result<(), Stop> + Send + 'static,
    {
        let id = TaskId(self.shared.next.fetch_add(1, Ordering::Relaxed));
        let state = Arc::new(State::default());
        let handle = TaskHandle {
            id,
            state: state.clone(),
        };
        let lane = self.lane_of(&spec.lane);
        let queued = Queued {
            id,
            state: state.clone(),
            work: Box::new(work) as Work<M>,
            deadline: spec.deadline,
        };
        let rejected = {
            let Ok(mut lane_state) = lane.state.lock() else {
                return self.reject(handle, "the lane is broken");
            };
            if lane_state.closing {
                Some("the lane is shut down")
            } else if lane_state.stuck >= MAX_STUCK {
                Some("the lane has too many stuck workers")
            } else {
                lane_state.queue.push_back(queued);
                // A stuck worker does not count: the lane may grow by as many as are stuck.
                let room = lane.limit + lane_state.stuck;
                if lane_state.idle == 0 && lane_state.workers < room {
                    lane_state.workers += 1;
                    let (shared, lane) = (self.shared.clone(), lane.clone());
                    std::thread::Builder::new()
                        .name(format!("kit-tasks:{}", lane.name))
                        .spawn(move || worker(shared, lane))
                        .map_err(|_| lane_state.workers -= 1)
                        .ok();
                } else {
                    lane.wake.notify_one();
                }
                None
            }
        };
        match rejected {
            Some(reason) => self.reject(handle, reason),
            None => handle,
        }
    }

    fn reject(&self, handle: TaskHandle, reason: &str) -> TaskHandle {
        finish(
            &self.shared,
            handle.id,
            &handle.state,
            Outcome::Rejected(reason.to_owned()),
        );
        handle
    }

    fn lane_of(&self, name: &str) -> Arc<Lane<M>> {
        let mut lanes = self
            .shared
            .lanes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lanes
            .entry(name.to_owned())
            .or_insert_with(|| Arc::new(Lane::new(name, DEFAULT_WORKERS)))
            .clone()
    }

    /// Takes up to `max` events that are waiting and checks the deadlines. Call it once per frame
    /// with a limit that keeps the frame short; what is left comes with the next call.
    pub fn poll(&self, max: usize) -> Vec<Event<M>> {
        self.check_deadlines();
        let mut found = self.take_progress();
        found.extend(self.events.try_iter().take(max.saturating_sub(found.len())));
        found
    }

    fn take_progress(&self) -> Vec<Event<M>> {
        let Ok(running) = self.shared.running.lock() else {
            return Vec::new();
        };
        running
            .iter()
            .filter_map(|(id, run)| {
                let (done, total) = run.state.progress.lock().ok()?.take()?;
                Some(Event::Progress {
                    id: *id,
                    done,
                    total,
                })
            })
            .collect()
    }

    fn check_deadlines(&self) {
        let Ok(running) = self.shared.running.lock() else {
            return;
        };
        for (id, run) in running.iter() {
            let late = run.deadline.is_some_and(|d| run.started.elapsed() > d);
            if late && !run.state.detached.swap(true, Ordering::Relaxed) {
                run.lane.note_stuck();
                finish(&self.shared, *id, &run.state, Outcome::TimedOut);
            }
        }
    }

    /// Cancels everything and waits at most `wait` for the workers. Returns how many threads
    /// are still alive: stuck ones cannot be stopped, and the program must not wait for them.
    pub fn shutdown(&self, wait: Duration) -> usize {
        let lanes: Vec<Arc<Lane<M>>> = self
            .shared
            .lanes
            .lock()
            .map(|l| l.values().cloned().collect())
            .unwrap_or_default();
        for lane in &lanes {
            if let Ok(mut state) = lane.state.lock() {
                state.closing = true;
                let queued: Vec<_> = state.queue.drain(..).collect();
                drop(state);
                for task in queued {
                    finish(&self.shared, task.id, &task.state, Outcome::Cancelled);
                }
                lane.wake.notify_all();
            }
        }
        if let Ok(running) = self.shared.running.lock() {
            for run in running.values() {
                run.state.cancelled.store(true, Ordering::Relaxed);
            }
        }
        let end = Instant::now() + wait;
        loop {
            let alive: usize = lanes
                .iter()
                .map(|l| l.state.lock().map_or(0, |s| s.workers))
                .sum();
            if alive == 0 || Instant::now() >= end {
                return alive;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

impl<M: Send + 'static> Drop for Tasks<M> {
    fn drop(&mut self) {
        self.shutdown(Duration::ZERO);
    }
}

/// Sends the last event of a task, once.
fn finish<M>(shared: &Shared<M>, id: TaskId, state: &State, outcome: Outcome) {
    if state.finished.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Some((done, total)) = state.progress.lock().ok().and_then(|mut p| p.take()) {
        let _ = shared.events.send(Event::Progress { id, done, total });
    }
    let _ = shared.events.send(Event::Finished { id, outcome });
    (shared.wake)();
}

fn worker<M: Send + 'static>(shared: Arc<Shared<M>>, lane: Arc<Lane<M>>) {
    loop {
        let task = {
            let Ok(mut state) = lane.state.lock() else {
                return;
            };
            loop {
                if let Some(task) = state.queue.pop_front() {
                    break task;
                }
                if state.closing {
                    state.workers -= 1;
                    return;
                }
                state.idle += 1;
                let waited = lane.wake.wait_timeout(state, IDLE_TIMEOUT);
                let Ok((mut guard, timeout)) = waited else {
                    return;
                };
                guard.idle -= 1;
                state = guard;
                if timeout.timed_out() && state.queue.is_empty() {
                    state.workers -= 1;
                    return;
                }
            }
        };
        run(&shared, &lane, task);
    }
}

fn run<M: Send + 'static>(shared: &Arc<Shared<M>>, lane: &Arc<Lane<M>>, task: Queued<M>) {
    let Queued {
        id,
        state,
        work,
        deadline,
    } = task;
    if state.cancelled.load(Ordering::Relaxed) {
        finish(shared, id, &state, Outcome::Cancelled);
        return;
    }
    if let Ok(mut running) = shared.running.lock() {
        running.insert(
            id,
            Running {
                started: Instant::now(),
                deadline,
                state: state.clone(),
                lane: lane.clone(),
            },
        );
    }
    let job = Job {
        id,
        state: state.clone(),
        events: shared.events.clone(),
        wake: shared.wake.clone(),
    };
    let result = catch_unwind(AssertUnwindSafe(|| work(&job)));
    if let Ok(mut running) = shared.running.lock() {
        running.remove(&id);
    }
    if state.detached.load(Ordering::Relaxed) {
        // The window was told long ago. This worker is back, so it is no longer stuck.
        if let Ok(mut lane_state) = lane.state.lock() {
            lane_state.stuck = lane_state.stuck.saturating_sub(1);
        }
        return;
    }
    let outcome = match result {
        Ok(Ok(())) => Outcome::Done,
        Ok(Err(Stop::Cancelled)) => Outcome::Cancelled,
        Ok(Err(Stop::Failed(reason))) => Outcome::Failed(reason),
        Err(payload) => Outcome::Panicked(panic_message(payload.as_ref())),
    };
    finish(shared, id, &state, outcome);
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_owned())
}
