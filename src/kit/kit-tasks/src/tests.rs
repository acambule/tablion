use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::*;

type Log = Vec<Event<String>>;

fn tasks() -> (Tasks<String>, Arc<AtomicUsize>) {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let tasks = Tasks::new(Arc::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
    }));
    (tasks, wakes)
}

/// Polls until `done` holds for what was collected, or fails after two seconds.
fn collect(tasks: &Tasks<String>, done: impl Fn(&Log) -> bool) -> Log {
    let mut log = Vec::new();
    let end = Instant::now() + Duration::from_secs(2);
    while !done(&log) {
        assert!(Instant::now() < end, "timed out, got {log:?}");
        log.extend(tasks.poll(100));
        std::thread::sleep(Duration::from_millis(2));
    }
    log
}

fn outcome(log: &Log, id: TaskId) -> Option<Outcome> {
    log.iter().find_map(|e| match e {
        Event::Finished { id: i, outcome } if *i == id => Some(outcome.clone()),
        _ => None,
    })
}

fn finished(log: &Log, handle: &TaskHandle) -> bool {
    outcome(log, handle.id()).is_some()
}

#[test]
fn a_task_reports_messages_progress_and_ends() {
    let (tasks, wakes) = tasks();
    let task = tasks.spawn(Spec::default(), |job| {
        job.send("first".into());
        job.progress(1, Some(2));
        job.send("second".into());
        Ok(())
    });
    let log = collect(&tasks, |l| finished(l, &task));
    let messages: Vec<&str> = log
        .iter()
        .filter_map(|e| match e {
            Event::Message { message, .. } => Some(message.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(messages, ["first", "second"]);
    assert_eq!(outcome(&log, task.id()), Some(Outcome::Done));
    assert!(matches!(log.last(), Some(Event::Finished { .. })));
    assert!(wakes.load(Ordering::Relaxed) > 0);
    assert!(task.is_finished());
}

#[test]
fn only_the_latest_progress_is_kept() {
    let (tasks, _) = tasks();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let task = tasks.spawn(Spec::default(), move |job| {
        for done in 1..=1000 {
            job.progress(done, Some(1000));
        }
        let _ = wait.recv_timeout(Duration::from_secs(2));
        Ok(())
    });
    let log = collect(&tasks, |l| {
        l.iter()
            .any(|e| matches!(e, Event::Progress { done: 1000, .. }))
    });
    let steps = log
        .iter()
        .filter(|e| matches!(e, Event::Progress { .. }))
        .count();
    assert!(steps < 1000, "{steps} progress events");
    go.send(()).unwrap();
    collect(&tasks, |l| finished(l, &task));
}

#[test]
fn failures_and_panics_are_outcomes_and_the_worker_goes_on() {
    let (tasks, _) = tasks();
    tasks.lane("one", 1);
    let failed = tasks.spawn(Spec::lane("one"), |_| Err("no space left".into()));
    let io = tasks.spawn(Spec::lane("one"), |_| {
        Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into())
    });
    let panicked = tasks.spawn(Spec::lane("one"), |_| panic!("boom {}", 7));
    let after = tasks.spawn(Spec::lane("one"), |_| Ok(()));
    let log = collect(&tasks, |l| finished(l, &after));
    assert_eq!(
        outcome(&log, failed.id()),
        Some(Outcome::Failed("no space left".into()))
    );
    assert!(matches!(outcome(&log, io.id()), Some(Outcome::Failed(_))));
    assert_eq!(
        outcome(&log, panicked.id()),
        Some(Outcome::Panicked("boom 7".into()))
    );
    assert_eq!(outcome(&log, after.id()), Some(Outcome::Done));
}

#[test]
fn a_running_task_stops_when_it_checks() {
    let (tasks, _) = tasks();
    let started = Arc::new(AtomicBool::new(false));
    let flag = started.clone();
    let task = tasks.spawn(Spec::default(), move |job| {
        flag.store(true, Ordering::Relaxed);
        loop {
            job.check()?;
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    while !started.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(1));
    }
    task.cancel();
    let log = collect(&tasks, |l| finished(l, &task));
    assert_eq!(outcome(&log, task.id()), Some(Outcome::Cancelled));
}

#[test]
fn a_task_that_waits_in_the_queue_can_be_cancelled_and_never_runs() {
    let (tasks, _) = tasks();
    tasks.lane("one", 1);
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let blocker = tasks.spawn(Spec::lane("one"), move |_| {
        let _ = wait.recv_timeout(Duration::from_secs(2));
        Ok(())
    });
    let ran = Arc::new(AtomicBool::new(false));
    let flag = ran.clone();
    let queued = tasks.spawn(Spec::lane("one"), move |_| {
        flag.store(true, Ordering::Relaxed);
        Ok(())
    });
    queued.cancel();
    go.send(()).unwrap();
    let log = collect(&tasks, |l| finished(l, &blocker) && finished(l, &queued));
    assert_eq!(outcome(&log, queued.id()), Some(Outcome::Cancelled));
    assert!(!ran.load(Ordering::Relaxed));
}

#[test]
fn a_lane_never_runs_more_tasks_at_once_than_it_has_workers() {
    let (tasks, _) = tasks();
    tasks.lane("two", 2);
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let handles: Vec<TaskHandle> = (0..8)
        .map(|_| {
            let (now, most) = (now.clone(), most.clone());
            tasks.spawn(Spec::lane("two"), move |_| {
                let running = now.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(running, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(10));
                now.fetch_sub(1, Ordering::SeqCst);
                Ok(())
            })
        })
        .collect();
    collect(&tasks, |l| handles.iter().all(|h| finished(l, h)));
    assert_eq!(most.load(Ordering::SeqCst), 2);
}

#[test]
fn a_stuck_task_times_out_without_taking_the_lane_down_and_its_results_are_dropped() {
    let (tasks, _) = tasks();
    tasks.lane("mount", 1);
    let (release, hold) = std::sync::mpsc::channel::<()>();
    let stuck = tasks.spawn(
        Spec::lane("mount").with_deadline(Duration::from_millis(30)),
        move |job| {
            // A system call on a dead drive does not look at the cancel flag.
            let _ = hold.recv_timeout(Duration::from_secs(5));
            job.send("too late".into());
            Ok(())
        },
    );
    let log = collect(&tasks, |l| finished(l, &stuck));
    assert_eq!(outcome(&log, stuck.id()), Some(Outcome::TimedOut));
    // The only worker of the lane is stuck, yet new work still runs.
    let next = tasks.spawn(Spec::lane("mount"), |job| {
        job.send("fresh".into());
        Ok(())
    });
    let log = collect(&tasks, |l| finished(l, &next));
    assert_eq!(outcome(&log, next.id()), Some(Outcome::Done));
    release.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let late = tasks.poll(100);
    assert!(
        late.iter()
            .all(|e| !matches!(e, Event::Message { message, .. } if message == "too late")),
        "{late:?}"
    );
    assert!(
        late.iter()
            .all(|e| !matches!(e, Event::Finished { id, .. } if *id == stuck.id()))
    );
}

#[test]
fn a_lane_with_too_many_stuck_workers_turns_new_tasks_down() {
    let (tasks, _) = tasks();
    tasks.lane("dead", 1);
    let (release, hold) = std::sync::mpsc::channel::<()>();
    let hold = Arc::new(Mutex::new(hold));
    for _ in 0..3 {
        let hold = hold.clone();
        let task = tasks.spawn(
            Spec::lane("dead").with_deadline(Duration::from_millis(10)),
            move |_| {
                let rx = hold.lock().unwrap();
                let _ = rx.recv_timeout(Duration::from_secs(5));
                Ok(())
            },
        );
        collect(&tasks, |l| finished(l, &task));
    }
    let turned_down = tasks.spawn(Spec::lane("dead"), |_| Ok(()));
    let log = collect(&tasks, |l| finished(l, &turned_down));
    assert!(matches!(
        outcome(&log, turned_down.id()),
        Some(Outcome::Rejected(_))
    ));
    // Another lane is not affected.
    let fine = tasks.spawn(Spec::lane("healthy"), |_| Ok(()));
    let log = collect(&tasks, |l| finished(l, &fine));
    assert_eq!(outcome(&log, fine.id()), Some(Outcome::Done));
    drop(release);
}

#[test]
fn shutdown_cancels_and_does_not_wait_for_stuck_threads() {
    let (tasks, _) = tasks();
    tasks.lane("one", 1);
    let (release, hold) = std::sync::mpsc::channel::<()>();
    let started = Arc::new(AtomicBool::new(false));
    let flag = started.clone();
    tasks.spawn(Spec::lane("one"), move |_| {
        flag.store(true, Ordering::Relaxed);
        let _ = hold.recv_timeout(Duration::from_secs(5));
        Ok(())
    });
    let queued = tasks.spawn(Spec::lane("one"), |_| Ok(()));
    while !started.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(1));
    }
    let begun = Instant::now();
    let left = tasks.shutdown(Duration::from_millis(50));
    assert_eq!(left, 1);
    assert!(begun.elapsed() < Duration::from_secs(1));
    let log = tasks.poll(100);
    assert_eq!(outcome(&log, queued.id()), Some(Outcome::Cancelled));
    let after = tasks.spawn(Spec::lane("one"), |_| Ok(()));
    assert!(matches!(
        outcome(&tasks.poll(100), after.id()),
        Some(Outcome::Rejected(_))
    ));
    drop(release);
}

#[test]
fn poll_takes_only_as_many_events_as_asked_for() {
    let (tasks, _) = tasks();
    let task = tasks.spawn(Spec::default(), |job| {
        for n in 0..10 {
            job.send(n.to_string());
        }
        Ok(())
    });
    while !task.is_finished() {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(tasks.poll(4).len(), 4);
    let rest: Log = std::iter::from_fn(|| Some(tasks.poll(4)))
        .take(3)
        .flatten()
        .collect();
    assert_eq!(rest.len(), 7);
}
