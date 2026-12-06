//! The engine as a service: a worker thread with a queue. Jobs run one after the other; the
//! caller sends [`Command`]s and gets [`Event`]s through a function it provides, so the window
//! thread never waits (rule R1).

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::control::{Control, Host};
use super::journal::Journal;
use super::protocol::*;
use super::run::run;

enum Answer {
    Conflict {
        id: u64,
        resolution: Resolution,
        for_all: bool,
    },
    Failure {
        id: u64,
        choice: FailureChoice,
        for_all: bool,
    },
}

struct Handle {
    control: Arc<Control>,
    answers: Sender<Answer>,
}

type Jobs = Arc<Mutex<HashMap<JobId, Arc<Handle>>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the worker thread receives.
struct Queued {
    job: JobId,
    request: OperationRequest,
    handle: Arc<Handle>,
    answers: Receiver<Answer>,
}

/// The operation engine. Dropping it cancels all jobs; it does not wait for them.
pub struct Engine {
    queue: Sender<Queued>,
    jobs: Jobs,
    next: AtomicU64,
    sink: Arc<dyn Fn(Event) + Send + Sync>,
}

impl Engine {
    /// Starts the worker. `on_event` is called on the worker thread for every event; it should
    /// only hand the event on (a channel) and wake the window.
    pub fn start(on_event: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self::start_with(None, on_event)
    }

    /// Like [`Engine::start`], with a journal: every job is written to it before it starts, and
    /// a job whose entry cannot be written does not start.
    pub fn start_with(
        journal: Option<Journal>,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        let (queue, jobs_rx) = channel::<Queued>();
        let jobs: Jobs = Arc::default();
        let sink: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(on_event);
        let worker_sink = Arc::clone(&sink);
        let worker_jobs = Arc::clone(&jobs);
        // A thread that cannot start leaves a queue nobody works on; jobs then never finish,
        // which the caller sees as missing events. Nothing in the file system is touched.
        let _ = std::thread::Builder::new()
            .name("fileops-engine".into())
            .spawn(move || work(jobs_rx, worker_sink, worker_jobs, journal));
        Self {
            queue,
            jobs,
            next: AtomicU64::new(1),
            sink,
        }
    }

    /// Queues a job and returns its number.
    pub fn submit(&self, request: OperationRequest) -> JobId {
        let job = JobId(self.next.fetch_add(1, Ordering::Relaxed));
        self.enqueue(job, request);
        job
    }

    fn enqueue(&self, job: JobId, request: OperationRequest) {
        let (answers_tx, answers) = channel();
        let handle = Arc::new(Handle {
            control: Arc::new(Control::new()),
            answers: answers_tx,
        });
        lock(&self.jobs).insert(job, Arc::clone(&handle));
        (self.sink)(Event::Progress(Progress {
            job,
            phase: Phase::Queued,
            files_done: 0,
            files_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            current: RawPath::default(),
            paused: false,
        }));
        let queued = Queued {
            job,
            request,
            handle,
            answers,
        };
        if self.queue.send(queued).is_err() {
            lock(&self.jobs).remove(&job);
        }
    }

    /// Carries out a command. Commands for jobs that are gone are ignored.
    pub fn send(&self, command: Command) {
        match command {
            Command::Submit { job, request } => self.enqueue(job, request),
            Command::Pause(job) => self.with(job, |h| h.control.pause()),
            Command::Resume(job) => self.with(job, |h| h.control.resume()),
            Command::Cancel(job) => self.with(job, |h| h.control.cancel()),
            Command::Resolve {
                job,
                id,
                resolution,
                for_all,
            } => self.with(job, |h| {
                let _ = h.answers.send(Answer::Conflict {
                    id,
                    resolution,
                    for_all,
                });
            }),
            Command::Decide {
                job,
                id,
                choice,
                for_all,
            } => self.with(job, |h| {
                let _ = h.answers.send(Answer::Failure {
                    id,
                    choice,
                    for_all,
                });
            }),
        }
    }

    pub fn cancel(&self, job: JobId) {
        self.send(Command::Cancel(job));
    }

    pub fn pause(&self, job: JobId) {
        self.send(Command::Pause(job));
    }

    pub fn resume(&self, job: JobId) {
        self.send(Command::Resume(job));
    }

    fn with(&self, job: JobId, f: impl FnOnce(&Handle)) {
        let handle = lock(&self.jobs).get(&job).cloned();
        if let Some(h) = handle {
            f(&h);
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        for handle in lock(&self.jobs).values() {
            handle.control.cancel();
        }
    }
}

fn work(
    queue: Receiver<Queued>,
    sink: Arc<dyn Fn(Event) + Send + Sync>,
    jobs: Jobs,
    journal: Option<Journal>,
) {
    while let Ok(queued) = queue.recv() {
        let Queued {
            job,
            request,
            handle,
            answers,
        } = queued;
        let mut host = ServiceHost {
            sink: &*sink,
            answers,
            control: &handle.control,
        };
        let entry = match journal.as_ref().map(|j| j.begin(job, &request)) {
            Some(Err(e)) => {
                (sink)(Event::Finished(Report {
                    job,
                    outcome: Outcome::Aborted,
                    done: Counts::default(),
                    items: Vec::new(),
                    failures: vec![e],
                    warnings: Vec::new(),
                }));
                lock(&jobs).remove(&job);
                continue;
            }
            Some(Ok(entry)) => Some(entry),
            None => None,
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            run(job, &request, &handle.control, &mut host)
        }));
        if let (Some(journal), Some(entry)) = (&journal, entry) {
            let ended = outcome.as_ref().map_or(Outcome::Aborted, |r| r.outcome);
            // Not being able to mark the end leaves an entry that looks interrupted; the
            // cleanup after it is harmless.
            let _ = journal.end(entry, ended);
        }
        if outcome.is_err() {
            // A panic ends this job, not the engine (section 5 of the architecture).
            (sink)(Event::Finished(Report {
                job,
                outcome: Outcome::Aborted,
                done: Counts::default(),
                items: Vec::new(),
                failures: vec![OpError {
                    kind: ErrorKind::Io,
                    path: RawPath::default(),
                    errno: None,
                    detail: "internal error in the operation engine".into(),
                }],
                warnings: Vec::new(),
            }));
        }
        lock(&jobs).remove(&job);
    }
}

struct ServiceHost<'a> {
    sink: &'a (dyn Fn(Event) + Send + Sync),
    answers: Receiver<Answer>,
    control: &'a Control,
}

impl ServiceHost<'_> {
    /// Waits for an answer to question `id`. `None` if the job is cancelled or nobody can
    /// answer any more.
    fn wait(&self, mut matches: impl FnMut(&Answer) -> bool) -> Option<Answer> {
        loop {
            if self.control.is_cancelled() {
                return None;
            }
            match self.answers.recv_timeout(Duration::from_millis(100)) {
                Ok(a) if matches(&a) => return Some(a),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

impl Host for ServiceHost<'_> {
    fn event(&mut self, event: Event) {
        (self.sink)(event);
    }

    fn conflict(&mut self, query: ConflictQuery) -> Option<(Resolution, bool)> {
        let id = query.id;
        (self.sink)(Event::Conflict(query));
        match self.wait(|a| matches!(a, Answer::Conflict { id: i, .. } if *i == id))? {
            Answer::Conflict {
                resolution,
                for_all,
                ..
            } => Some((resolution, for_all)),
            Answer::Failure { .. } => None,
        }
    }

    fn failure(&mut self, query: FailureQuery) -> Option<(FailureChoice, bool)> {
        let id = query.id;
        (self.sink)(Event::Failure(query));
        match self.wait(|a| matches!(a, Answer::Failure { id: i, .. } if *i == id))? {
            Answer::Failure {
                choice, for_all, ..
            } => Some((choice, for_all)),
            Answer::Conflict { .. } => None,
        }
    }
}
