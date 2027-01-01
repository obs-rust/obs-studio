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

use obs_util::ffi::tsan;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Default)]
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

    /// The lock, as TSan sees a C mutex: everything before an unlock comes
    /// before everything after a later lock.
    fn lock(&self) -> MutexGuard<'_, State> {
        let guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.state);
        guard
    }

    fn unlock(&self, guard: MutexGuard<'_, State>) {
        tsan::release(&self.state);
        drop(guard);
    }

    /// One more frame for the thread.
    pub fn post(&self) {
        let mut state = self.lock();
        state.posts = state.posts.saturating_add(1);
        self.wake.notify_one();
        self.unlock(state);
    }

    /// Returns once a post is there and takes it: true to encode, false once
    /// the thread is to stop.
    pub fn wait(&self) -> bool {
        let mut state = self.lock();
        while state.posts == 0 {
            tsan::release(&self.state);
            state = self
                .wake
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            tsan::acquire(&self.state);
        }
        state.posts = state.posts.saturating_sub(1);
        let go = !state.stop;
        self.unlock(state);
        go
    }

    /// Tells the thread to stop, and wakes it.
    pub fn stop(&self) {
        let mut state = self.lock();
        state.stop = true;
        state.posts = state.posts.saturating_add(1);
        self.wake.notify_one();
        self.unlock(state);
    }

    /// The thread encodes a frame.
    pub fn busy(&self) {
        let mut state = self.lock();
        state.busy = true;
        self.unlock(state);
    }

    /// The thread is done with the frame; wakes every idle wait.
    pub fn idle(&self) {
        let mut state = self.lock();
        state.busy = false;
        self.idle.notify_all();
        self.unlock(state);
    }

    /// Returns once the thread is idle.
    pub fn wait_idle(&self) {
        let mut state = self.lock();
        while state.busy {
            tsan::release(&self.state);
            state = self
                .idle
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            tsan::acquire(&self.state);
        }
        self.unlock(state);
    }

    /// Posts no wait has taken yet.
    #[must_use]
    pub fn posts(&self) -> usize {
        let state = self.lock();
        let posts = state.posts;
        self.unlock(state);
        posts
    }

    /// Whether [`Self::stop`] was called.
    #[must_use]
    pub fn stopped(&self) -> bool {
        let state = self.lock();
        let stop = state.stop;
        self.unlock(state);
        stop
    }

    /// Whether the thread is idle.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        let state = self.lock();
        let idle = !state.busy;
        self.unlock(state);
        idle
    }
}
