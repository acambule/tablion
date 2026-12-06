//! The operation engine (rules R5, R6, R7, R8, R10, R11).
//!
//! Every job goes through the same steps: plan (check the sources against what the user chose,
//! count the work), carry out (settle conflicts as they come up), check, report. Nothing is
//! overwritten before its replacement is complete: files are written under a temporary name and
//! put in place with `renameat2(RENAME_NOREPLACE)` or an atomic replacement.
//!
//! [`Engine`] runs jobs on a worker thread; [`run`] runs one job on the calling thread, which is
//! what the tests use. The types in [`protocol`] can be serialized.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod control;
mod data;
mod journal;
mod protocol;
mod run;
mod service;
mod sys;
mod transfer;
mod trash;

#[cfg(test)]
mod tests;

pub use control::{Collect, Control, Host};
pub use journal::{Interrupted, Journal, JournalState, Recovered};
pub use protocol::*;
pub use run::{TEMP_PREFIX, run};
pub use service::Engine;
