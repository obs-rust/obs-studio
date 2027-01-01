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

use obs_util::ffi::tsan;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

/// The stack of a worker thread (see the module docs).
pub const STACK_BYTES: usize = 8 * 1024 * 1024;

/// The thread name of a worker, as the C set it.
pub const THREAD_NAME: &str = "obs gpu encode worker";

/// One job of a run, called with its index.
pub type Job = Arc<dyn Fn(usize) + Send + Sync>;

struct Worker {
    start: Option<Sender<(Job, usize)>>,
    done: Receiver<()>,
    /// The address TSan orders each hand-off on: the job's data is written
    /// before the start and read after the done.
    order: Arc<u8>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn spawn(on_start: fn()) -> Option<Self> {
        let (start_tx, start_rx) = mpsc::channel::<(Job, usize)>();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let order = Arc::new(0_u8);
        let thread_order = Arc::clone(&order);
        let thread = thread::Builder::new()
            .name(THREAD_NAME.to_owned())
            .stack_size(STACK_BYTES)
            .spawn(move || {
                on_start();
                while let Ok((job, index)) = start_rx.recv() {
                    tsan::acquire(&*thread_order);
                    job(index);
                    drop(job);
                    tsan::release(&*thread_order);
                    if done_tx.send(()).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            start: Some(start_tx),
            done: done_rx,
            order,
            thread: Some(thread),
        })
    }
}

/// The worker threads of one GPU encode thread.
pub struct Pool {
    workers: Vec<Worker>,
    on_start: fn(),
}

impl Pool {
    /// A pool without workers; each worker thread calls `on_start` first.
    #[must_use]
    pub fn new(on_start: fn()) -> Self {
        Self {
            workers: Vec::new(),
            on_start,
        }
    }

    /// How many workers the pool has.
    #[must_use]
    pub fn workers(&self) -> usize {
        self.workers.len()
    }

    /// Adds workers until there are `needed`; false when a thread could not
    /// be created (the workers made so far stay).
    pub fn ensure(&mut self, needed: usize) -> bool {
        while self.workers.len() < needed {
            let Some(worker) = Worker::spawn(self.on_start) else {
                return false;
            };
            self.workers.push(worker);
        }
        true
    }

    /// Calls `job(0)` on this thread and `job(i)` on worker `i - 1`, and
    /// returns once every call has returned. False, and no call, when the
    /// pool has fewer than `count - 1` workers.
    pub fn run(&mut self, count: usize, job: &Job) -> bool {
        let Some(others) = count.checked_sub(1) else {
            return true;
        };
        let Some(workers) = self.workers.get(..others) else {
            return false;
        };

        let mut inline = Vec::new();
        for (index, worker) in (1..).zip(workers) {
            tsan::release(&*worker.order);
            let sent = worker
                .start
                .as_ref()
                .is_some_and(|start| start.send((Arc::clone(job), index)).is_ok());
            if !sent {
                inline.push(index);
            }
        }

        job(0);
        for &index in &inline {
            job(index);
        }

        for (index, worker) in (1..).zip(workers) {
            if !inline.contains(&index) {
                // An error: the thread is gone, its job has ended.
                let _ = worker.done.recv();
            }
            tsan::acquire(&*worker.order);
        }
        true
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        for worker in &mut self.workers {
            // Closing the start channel ends the worker's loop.
            drop(worker.start.take());
            if let Some(thread) = worker.thread.take() {
                let _ = thread.join();
            }
        }
    }
}
