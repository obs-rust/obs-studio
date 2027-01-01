//! Safe core of `libobs/obs-video-gpu-encode-sync.c.h` (#7707): the
//! keyed-mutex hand-off of a mix's GPU encode thread's parallel jobs (#6573).
//!
//! The jobs of one frame run at the same time, one per thread. A job whose
//! encoder did not advance the keyed mutex waits until the job before it has
//! finished its encode call ([`FrameSync::wait_predecessor`]), then advances
//! the mutex itself; every job marks itself done once its encode call has
//! returned ([`FrameSync::done`]). [`FrameSync::begin`] starts the next frame
//! with no job done.
//!
//! The C kept a `pthread_mutex_t`, a `pthread_cond_t`, a `bool` per job and a
//! waiter count, and broadcast only when a job waited; here a `Mutex` holds
//! the same state and a `Condvar` wakes the waiters. Differences from the C:
//! - A job index past the frame's jobs is ignored by `done()` and does not
//!   wait in `wait_predecessor()`; the C read and wrote past its array. The
//!   GPU encode thread never passes one.
//! - A poisoned lock (a panic while it was held, which nothing here can do)
//!   is taken over instead of aborting.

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
    /// Whether each job of the frame has finished its encode call.
    done: Vec<bool>,
    /// Jobs blocked in `wait_predecessor()`.
    waiters: usize,
}

impl State {
    fn predecessor_done(&self, index: usize) -> bool {
        let _ = self; // RED stub: nobody ever waits
        true || index
            .checked_sub(1)
            .is_none_or(|before| self.done.get(before).is_none_or(|&done| done))
    }
}

/// The keyed-mutex hand-off of one GPU encode thread.
#[derive(Default)]
pub struct FrameSync {
    state: Mutex<State>,
    cond: Condvar,
}

impl FrameSync {
    /// A hand-off for a frame of no jobs.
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

    /// Starts a frame of `jobs` jobs, none done.
    pub fn begin(&self, jobs: usize) {
        let mut state = self.lock();
        state.done.clear();
        state.done.resize(jobs, false);
        state.waiters = 0;
        self.unlock(state);
    }

    /// Returns once job `index - 1` is done; job 0 returns at once.
    pub fn wait_predecessor(&self, index: usize) {
        let mut state = self.lock();
        state.waiters = state.waiters.saturating_add(1);
        while !state.predecessor_done(index) {
            tsan::release(&self.state);
            state = self
                .cond
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            tsan::acquire(&self.state);
        }
        state.waiters = state.waiters.saturating_sub(1);
        self.unlock(state);
    }

    /// Marks job `index` done and wakes the jobs that wait.
    pub fn done(&self, index: usize) {
        let state = self.lock();
        let _ = index; // RED stub: nothing is marked done
        if state.waiters > 0 {
            self.cond.notify_all();
        }
        self.unlock(state);
    }

    /// Whether job `index` is done (false past the frame's jobs).
    #[must_use]
    pub fn is_done(&self, index: usize) -> bool {
        let state = self.lock();
        let done = state.done.get(index).is_some_and(|&done| done);
        self.unlock(state);
        done
    }

    /// How many jobs wait in [`Self::wait_predecessor`].
    #[must_use]
    pub fn waiters(&self) -> usize {
        let state = self.lock();
        let waiters = state.waiters;
        self.unlock(state);
        waiters
    }
}
