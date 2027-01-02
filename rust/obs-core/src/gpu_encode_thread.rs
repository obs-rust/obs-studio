//! Safe core of `libobs/obs-video-gpu-encode-thread.c.h` (#7707): the
//! thread of a mix's GPU encode loop.
//!
//! `init_gpu_encoding()` starts the loop on its own thread
//! ([`EncodeThread::start`]) and `stop_gpu_encoding_thread()`, after it told
//! the loop to stop, waits until it has returned ([`EncodeThread::join`]).
//! The C kept a `pthread_t` and a `gpu_encode_thread_initialized` flag in
//! the mix; here the thread is a [`JoinHandle`], and a started thread is a
//! handle (the mix holds NULL for none).
//!
//! Differences from the C:
//! - The thread gets 8 MiB of stack, glibc's default for `pthread_create()`
//!   and at least the default of every other host: it runs encoder plugin
//!   code. It is named [`THREAD_NAME`] from its start, the name the loop
//!   gives itself.
//! - A body that panics (a C body cannot) ends the thread; the join still
//!   returns.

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

use std::thread::{self, JoinHandle};

/// The stack of the thread (see the module docs).
pub const STACK_BYTES: usize = 8 * 1024 * 1024;

/// The name of the thread, as the loop sets it.
pub const THREAD_NAME: &str = "obs gpu encode thread";

/// A started GPU encode thread.
pub struct EncodeThread {
    thread: JoinHandle<()>,
}

impl EncodeThread {
    /// Runs `body` on a new thread. `None` when no thread could be started.
    pub fn start(body: impl FnOnce() + Send + 'static) -> Option<Self> {
        thread::Builder::new()
            .name(THREAD_NAME.to_owned())
            .stack_size(STACK_BYTES)
            .spawn(body)
            .ok()
            .map(|thread| Self { thread })
    }

    /// Whether the body has returned.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.thread.is_finished()
    }

    /// Returns once the body has returned (or panicked).
    pub fn join(self) {
        let _ = self.thread.join();
    }
}
