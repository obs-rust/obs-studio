//! Safe core of `libobs/obs-video-gpu-encode-gate.c.h` (#7707): the
//! teardown gate of a mix's GPU encoders.
//!
//! `start_gpu_encode()` and `stop_gpu_encode()`
//! ([`crate::gpu_encode_start_stop`]) hold the gate's lock
//! ([`TeardownGate::lock`], [`TeardownGate::unlock`]) across their steps, in
//! the order gate, graphics, `gpu_encoder_mutex`. While a stop tears the pool
//! down ([`TeardownGate::set_tearing_down`]) a start waits
//! ([`TeardownGate::wait`]) until the stop wakes it
//! ([`TeardownGate::wake`]); the last stop also waits until no other stop
//! still waits for the pool to go inactive ([`TeardownGate::add_waiter`],
//! [`TeardownGate::remove_waiter`], [`TeardownGate::has_waiters`], #7093).
//! A new gate is not locked, not tearing down and has no waiter.
//!
//! The C kept a `pthread_mutex_t`, a `pthread_cond_t`, a `bool` and a `long`
//! in the mix. Here one `Mutex` holds whether the lock is taken, the flag,
//! the count and a wake count; one `Condvar` wakes a lock that waits for the
//! lock to be free, the other a wait for a wake. The lock is held across
//! calls into the host, so it is a flag, not a guard. A wait lets the lock
//! go, returns after a later wake (never spuriously, where the C condition
//! could), and takes the lock back first. A poisoned lock (a panic while it
//! was held, which nothing here can do) is taken over instead of aborting.
//! As in the C, the flag and the count are only read and set with the lock
//! held, and taking a waiter off an empty count goes below zero.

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
    /// The gate's lock is taken.
    held: bool,
    /// A stop tears the pool down.
    tearing_down: bool,
    /// Stops that still wait for the pool to go inactive (the C `long`).
    stop_waiters: i64,
    /// Wakes so far; a wait returns once it changed.
    wakes: u64,
}

/// The teardown gate of one mix's GPU encoders.
#[derive(Default)]
pub struct TeardownGate {
    state: Mutex<State>,
    free: Condvar,
    woken: Condvar,
}

impl TeardownGate {
    /// Not locked, not tearing down, no waiter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The inner lock, as TSan sees a C mutex.
    fn inner(&self) -> MutexGuard<'_, State> {
        let guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.state);
        guard
    }

    fn release(&self, guard: MutexGuard<'_, State>) {
        tsan::release(&self.state);
        drop(guard);
    }

    /// Waits on `condvar` with the inner lock, as TSan sees a C condition.
    fn wait_on<'a>(
        &self,
        condvar: &Condvar,
        guard: MutexGuard<'a, State>,
    ) -> MutexGuard<'a, State> {
        tsan::release(&self.state);
        let guard = condvar.wait(guard).unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.state);
        guard
    }

    /// Takes the lock once it is free, with the inner lock held.
    fn take<'a>(&self, mut state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        while state.held {
            state = self.wait_on(&self.free, state);
        }
        state.held = true;
        state
    }

    /// Takes the gate's lock; returns once no other caller holds it.
    pub fn lock(&self) {
        let state = self.inner();
        let state = self.take(state);
        self.release(state);
    }

    /// Lets the gate's lock go.
    pub fn unlock(&self) {
        let mut state = self.inner();
        state.held = false;
        self.free.notify_one();
        self.release(state);
    }

    /// With the lock held: lets it go, returns after the next wake with the
    /// lock taken back. Always true (the C wait's success).
    pub fn wait(&self) -> bool {
        let mut state = self.inner();
        let seen = state.wakes;
        state.held = false;
        self.free.notify_one();
        while state.wakes == seen {
            state = self.wait_on(&self.woken, state);
        }
        let state = self.take(state);
        self.release(state);
        true
    }

    /// Wakes every wait. Always true (the C broadcast's success).
    pub fn wake(&self) -> bool {
        let mut state = self.inner();
        state.wakes = state.wakes.wrapping_add(1);
        self.woken.notify_all();
        self.release(state);
        true
    }

    /// Whether a stop tears the pool down.
    #[must_use]
    pub fn tearing_down(&self) -> bool {
        let state = self.inner();
        let tearing_down = state.tearing_down;
        self.release(state);
        tearing_down
    }

    /// Marks, or clears, the teardown.
    pub fn set_tearing_down(&self, tearing_down: bool) {
        let mut state = self.inner();
        state.tearing_down = tearing_down;
        self.release(state);
    }

    /// One more stop waits for the pool to go inactive.
    pub fn add_waiter(&self) {
        let mut state = self.inner();
        state.stop_waiters = state.stop_waiters.wrapping_add(1);
        self.release(state);
    }

    /// One stop's wait is over; true when no stop waits any more.
    pub fn remove_waiter(&self) -> bool {
        let mut state = self.inner();
        state.stop_waiters = state.stop_waiters.wrapping_sub(1);
        let none = state.stop_waiters == 0;
        self.release(state);
        none
    }

    /// Whether a stop still waits for the pool to go inactive.
    #[must_use]
    pub fn has_waiters(&self) -> bool {
        self.waiters() != 0
    }

    /// The count of stops that still wait.
    #[must_use]
    pub fn waiters(&self) -> i64 {
        let state = self.inner();
        let waiters = state.stop_waiters;
        self.release(state);
        waiters
    }

    /// Whether a caller holds the lock.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        let state = self.inner();
        let held = state.held;
        self.release(state);
        held
    }
}
