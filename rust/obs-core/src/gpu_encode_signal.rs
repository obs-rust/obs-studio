//! Safe core of `libobs/obs-video-gpu-encode-signal.c.h` (#7707): the
//! signals of a mix's GPU encode thread.
//!
//! The render posts once for every frame it queued for the thread
//! ([`EncodeSignal::post`]). The thread waits for each post
//! ([`EncodeSignal::wait`]) and leaves its loop when the wait says so: once
//! [`EncodeSignal::stop`] was called, which posts too. Around each frame's
//! encode the thread marks itself busy ([`EncodeSignal::busy`]) and idle
//! again ([`EncodeSignal::idle`]); a texture encoder that stops waits until
//! it is idle ([`EncodeSignal::wait_idle`]) before it lets the thread's pool
//! go. A new signal is idle, not stopped, with no post.
//!
//! The C kept an `os_sem_t`, a `volatile bool` stop flag and a manual
//! `os_event_t` in the mix; here one `Mutex` holds the post count, the flag
//! and the idle state, and two `Condvar`s wake the waiters. As in the C, a
//! wait takes one post and then reads the flag, so a post queued before the
//! stop is not seen once the stop was called. A poisoned lock (a panic while
//! it was held, which nothing here can do) is taken over instead of
//! aborting. Difference from the C: the post count saturates at
//! `usize::MAX` (the C semaphore's limit is the platform's).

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

use std::sync::{Condvar, Mutex};

#[derive(Default)]
#[allow(dead_code)]
struct State {
    /// Posts no wait has taken yet.
    posts: usize,
    /// `stop()` was called.
    stop: bool,
    /// The thread is encoding a frame.
    busy: bool,
}

/// The signals of one GPU encode thread.
#[derive(Default)]
pub struct EncodeSignal {
    state: Mutex<State>,
    wake: Condvar,
    idle: Condvar,
}

impl EncodeSignal {
    /// Idle, not stopped, no post.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// RED stub (#7707): no post is kept.
    pub fn post(&self) {
        drop(&self.state);
    }

    /// RED stub: never lets the thread encode.
    pub fn wait(&self) -> bool {
        let _ = (&self.wake, &self.idle);
        false
    }

    /// RED stub.
    pub fn stop(&self) {}

    /// RED stub.
    pub fn busy(&self) {}

    /// RED stub.
    pub fn idle(&self) {}

    /// RED stub: returns at once.
    pub fn wait_idle(&self) {}

    /// RED stub.
    #[must_use]
    pub fn posts(&self) -> usize {
        0
    }

    /// RED stub.
    #[must_use]
    pub fn stopped(&self) -> bool {
        false
    }

    /// RED stub.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        true
    }
}
