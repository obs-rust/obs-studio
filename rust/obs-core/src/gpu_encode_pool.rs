//! Safe core of `libobs/obs-video-gpu-encode-pool.c.h` (#7707): the worker
//! threads of a mix's GPU encode thread (#6573).
//!
//! The GPU encode thread runs the first job of a frame itself and hands each
//! other job to one worker; [`Pool::run`] returns once every job has
//! returned. A worker keeps its thread for the next frame, and the pool only
//! grows ([`Pool::ensure`]). Dropping the pool stops and joins every worker.
//!
//! Each worker has its own start and done channel, as the C had its own two
//! semaphores. Differences from the C:
//! - A worker thread that is gone (a job that panicked, which a C job cannot
//!   do) ends its part of the run instead of hanging it: its job runs on the
//!   calling thread, or its done wait returns.
//! - `run()` with more jobs than workers + 1 runs none and returns false; the
//!   C read past its worker array.
//! - The worker threads get 8 MiB of stack, glibc's default for
//!   `pthread_create()` and at least the default of every other host: they
//!   run encoder plugin code.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use std::sync::Arc;

/// The stack of a worker thread (see the module docs).
pub const STACK_BYTES: usize = 8 * 1024 * 1024;

/// The thread name of a worker, as the C set it.
pub const THREAD_NAME: &str = "obs gpu encode worker";

/// One job of a run, called with its index.
pub type Job = Arc<dyn Fn(usize) + Send + Sync>;

/// The worker threads of one GPU encode thread (RED: no workers yet).
pub struct Pool {
    on_start: fn(),
}

impl Pool {
    /// A pool without workers; each worker thread calls `on_start` first.
    #[must_use]
    pub fn new(on_start: fn()) -> Self {
        Self { on_start }
    }

    /// How many workers the pool has.
    #[must_use]
    pub fn workers(&self) -> usize {
        let _ = self.on_start;
        0
    }

    /// RED stub.
    pub fn ensure(&mut self, needed: usize) -> bool {
        let _ = needed;
        false
    }

    /// RED stub.
    pub fn run(&mut self, count: usize, job: &Job) -> bool {
        let _ = (count, job);
        false
    }
}
