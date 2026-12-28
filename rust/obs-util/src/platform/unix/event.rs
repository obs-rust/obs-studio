//! POSIX `os_event_t` from `libobs/util/threading-posix.c`: a mutex, a
//! condvar, and the signalled/manual flags.
//!
//! Documented difference (testing-policy known difference):
//! [`Event::timed_wait`] uses a relative monotonic timeout
//! (`Condvar::wait_timeout`), while the C recomputes a
//! `CLOCK_REALTIME`/`gettimeofday` absolute deadline on every loop
//! iteration. The two diverge only across a wall-clock jump during a
//! wait. Spurious wakeups behave the same: both restart the full timeout.
//!
//! Intentional difference (bug fix, #7860): [`Event::signal`] wakes every
//! waiter of a manual event (`notify_all`), as `SetEvent` does on
//! Windows. The C calls `pthread_cond_signal` for both types, so a second
//! thread already asleep on a signalled manual event sleeps on until
//! another signal. Automatic events still wake one waiter.

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::ffi::tsan;
use crate::platform::EventType;

/// Which condvar wake primitive `signal` dispatches: `One` for an
/// automatic event (`pthread_cond_signal`), `All` for a manual one.
/// Recording the dispatch choice lets a unit test assert it exactly,
/// which a wake count under real concurrency cannot (a manual event
/// legitimately releases an extra waiter on a spurious wakeup).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Notify {
    One = 1,
    All = 2,
}

/// Condvar that records which wake primitive each call dispatches. The
/// record lives inside the forwarding method, so a mutant that changes
/// `One`'s action to `notify_all` is observed as `All`. A store beside
/// the call would not see the mutation.
struct NotifyCondvar(Condvar, #[cfg(test)] std::sync::atomic::AtomicU8);

impl NotifyCondvar {
    #[inline]
    fn new() -> Self {
        Self(
            Condvar::new(),
            #[cfg(test)]
            std::sync::atomic::AtomicU8::new(0),
        )
    }

    #[inline]
    fn notify_one(&self) {
        #[cfg(test)]
        self.1.store(1, std::sync::atomic::Ordering::SeqCst);
        self.0.notify_one();
    }

    #[inline]
    fn notify_all(&self) {
        #[cfg(test)]
        self.1.store(2, std::sync::atomic::Ordering::SeqCst);
        self.0.notify_all();
    }

    #[inline]
    fn wait<'a>(&self, guard: MutexGuard<'a, bool>) -> std::sync::LockResult<MutexGuard<'a, bool>> {
        self.0.wait(guard)
    }

    #[inline]
    fn wait_timeout<'a>(
        &self,
        guard: MutexGuard<'a, bool>,
        dur: Duration,
    ) -> std::sync::LockResult<(MutexGuard<'a, bool>, std::sync::WaitTimeoutResult)> {
        self.0.wait_timeout(guard, dur)
    }
}

/// `os_event_t`: mutex + condvar + `signalled`/`manual` in the C.
pub struct Event {
    signalled: Mutex<bool>,
    cond: NotifyCondvar,
    manual: bool,
    /// Threads currently blocked inside a condvar wait call. Debug
    /// builds only; lets stress tests prove every waiter is asleep
    /// before signalling instead of relying on a settle window.
    #[cfg(debug_assertions)]
    waiting: std::sync::atomic::AtomicUsize,
    /// Whether `signalled` was locked when the last wake was dispatched:
    /// 0 none yet, 1 locked, 2 unlocked. Test builds only.
    #[cfg(test)]
    locked_at_notify: std::sync::atomic::AtomicU8,
}

impl Event {
    pub fn new(event_type: EventType) -> Self {
        Self {
            signalled: Mutex::new(false),
            cond: NotifyCondvar::new(),
            manual: event_type == EventType::Manual,
            #[cfg(debug_assertions)]
            waiting: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            locked_at_notify: std::sync::atomic::AtomicU8::new(0),
        }
    }

    /// Single dispatch point for condvar wakes; `signal` picks `One`
    /// for an automatic event and `All` for a manual one. The [`NotifyCondvar`] records
    /// the primitive actually invoked, inside the forwarding method.
    fn notify(&self, kind: Notify) {
        #[cfg(test)]
        self.locked_at_notify.store(
            match self.signalled.try_lock() {
                Err(std::sync::TryLockError::WouldBlock) => 1,
                _ => 2,
            },
            std::sync::atomic::Ordering::SeqCst,
        );
        match kind {
            Notify::One => self.cond.notify_one(),
            Notify::All => self.cond.notify_all(),
        }
    }

    /// Wake primitive last dispatched through the condvar: `Some(One)`
    /// for `notify_one`, `Some(All)` for `notify_all`, `None` if none
    /// has run yet. Test builds only.
    #[cfg(test)]
    fn last_notify_kind(&self) -> Option<Notify> {
        match self.cond.1.load(std::sync::atomic::Ordering::SeqCst) {
            1 => Some(Notify::One),
            2 => Some(Notify::All),
            _ => None,
        }
    }

    /// Number of threads blocked inside a wait call right now. Debug
    /// builds only (the lib is built in dev profile for `cargo test`);
    /// lets a test gate a signal on every waiter being asleep rather
    /// than on a timing window.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn waiting_count(&self) -> usize {
        self.waiting.load(std::sync::atomic::Ordering::Acquire)
    }

    #[inline]
    fn begin_wait(&self) {
        #[cfg(debug_assertions)]
        self.waiting
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }

    #[inline]
    fn end_wait(&self) {
        #[cfg(debug_assertions)]
        self.waiting
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }

    /// Consume the signal, as the C does on a successful wait/try of an
    /// auto-reset event. Caller holds the lock. TSan does not see this
    /// `Mutex` and `Condvar`, so tell it that this wait comes after the
    /// signal (#3507).
    fn consume(&self, signalled: &mut MutexGuard<'_, bool>) {
        tsan::acquire(&self.signalled);
        if !self.manual {
            **signalled = false;
        }
    }

    /// `os_event_wait`: block until signalled; an auto event consumes it.
    /// Poison is treated as success: the C mutex has no poisoning, and a
    /// panicking neighbor thread must not break the primitive.
    pub fn wait(&self) {
        let mut signalled = self.signalled.lock().unwrap_or_else(|e| e.into_inner());
        while !*signalled {
            self.begin_wait();
            signalled = self.cond.wait(signalled).unwrap_or_else(|e| e.into_inner());
            self.end_wait();
        }
        self.consume(&mut signalled);
    }

    /// `os_event_timedwait`: like `wait` but gives up after `milliseconds`;
    /// returns whether the event was signalled. The C recomputes the
    /// absolute deadline from the current time on every loop iteration, so
    /// a spurious wakeup restarts the full timeout, mirrored here.
    /// `milliseconds` is the C `unsigned long` (`u64` on LP64, which is
    /// every Unix this shim compiles for).
    pub fn timed_wait(&self, milliseconds: u64) -> bool {
        let timeout = Duration::from_millis(milliseconds);
        let mut signalled = self.signalled.lock().unwrap_or_else(|e| e.into_inner());
        while !*signalled {
            self.begin_wait();
            let (guard, result) = self
                .cond
                .wait_timeout(signalled, timeout)
                .unwrap_or_else(|e| e.into_inner());
            self.end_wait();
            signalled = guard;
            if result.timed_out() && !*signalled {
                return false;
            }
        }
        self.consume(&mut signalled);
        true
    }

    /// `os_event_try`: non-blocking wait; an auto event consumes the signal.
    pub fn try_wait(&self) -> bool {
        let mut signalled = self.signalled.lock().unwrap_or_else(|e| e.into_inner());
        if !*signalled {
            return false;
        }
        self.consume(&mut signalled);
        true
    }

    /// `os_event_signal`. A manual event wakes every waiter, an automatic
    /// one wakes one (#7860). The wake goes out with the lock held, as in C:
    /// once the lock is free, a waiter can see the flag, return, and
    /// destroy the event (`obs_queue_task` with `wait` does).
    pub fn signal(&self) {
        let mut signalled = self.signalled.lock().unwrap_or_else(|e| e.into_inner());
        tsan::release(&self.signalled);
        *signalled = true;
        self.notify(if self.manual {
            Notify::All
        } else {
            Notify::One
        });
        drop(signalled);
    }

    /// `os_event_reset`.
    pub fn reset(&self) {
        *self.signalled.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `os_event_signal` wakes every waiter of a manual event, as
    /// `SetEvent` does on Windows, and one waiter of an automatic event
    /// (#7860). The C reference signals one waiter for both. The seam
    /// records the dispatch decision, which does not depend on
    /// scheduling or on waiters being asleep.
    #[test]
    fn signal_wakes_all_waiters_of_a_manual_event_and_one_of_an_auto_event() {
        for (ty, want) in [
            (EventType::Auto, Notify::One),
            (EventType::Manual, Notify::All),
        ] {
            let ev = Event::new(ty);
            ev.signal();
            assert_eq!(ev.last_notify_kind(), Some(want), "{ty:?}");
        }
    }

    /// `os_event_signal` in C signals the condvar with the mutex held.
    /// A waiter that sees the flag returns as soon as it takes the lock,
    /// and `obs_queue_task` with `wait` then destroys the event. So the
    /// wake must go out before the unlock, or it touches a freed event.
    #[test]
    fn signal_wakes_with_the_lock_held() {
        for ty in [EventType::Auto, EventType::Manual] {
            let ev = Event::new(ty);
            ev.signal();
            assert_eq!(
                ev.locked_at_notify
                    .load(std::sync::atomic::Ordering::SeqCst),
                1,
                "the wake went out after the unlock"
            );
        }
    }
}
