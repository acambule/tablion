//! Background work for an application whose window must never wait.
//!
//! The window thread starts a task with [`Tasks::spawn`] and asks for what happened with
//! [`Tasks::poll`], once per frame. A task runs on a worker thread of its *lane*, reports
//! messages and progress, can be cancelled and ends with an [`Outcome`]:
//!
//! * **A panic is an outcome, not the end of the program** ([`Outcome::Panicked`]).
//! * **Cancelling is cooperative**: the task looks at [`Job::check`]. A task that does not
//!   (it hangs in a system call on a dead network drive) can be given a deadline. When it
//!   runs out, the window gets [`Outcome::TimedOut`] and goes on; the thread stays stuck, and what
//!   it reports later is dropped.
//! * **Lanes keep trouble apart.** A lane has a fixed number of workers. Give each mount point
//!   its own lane, and a dead drive can only use up its own workers. A lane with too many stuck
//!   workers turns new tasks down ([`Outcome::Rejected`]) instead of piling threads up.
//! * **Progress is not queued**: only the latest value of a task reaches the window.
//!
//! The crate knows nothing about windows. [`Tasks::new`] takes a function that wakes the window
//! up (in egui: `ctx.request_repaint()`), called when something new is waiting.

mod job;
mod lane;
mod tasks;

pub use job::{Job, Stop};
pub use tasks::{Event, Outcome, Spec, TaskHandle, TaskId, Tasks, Wake};

#[cfg(test)]
mod tests;
