//! The threads of one output and its stop guard, with one owner (#7705).
//!
//! Each output has one [`Reconnects`]: the reconnect threads that exist, the
//! one that is current, and the join of each. #6503, #7015 and #7653 were all
//! about a reconnect thread that ended at another time than its output
//! expected. The rules that make them impossible:
//!
//! - The table owns every handle, and every thread is joined exactly once.
//!   Nothing detaches.
//! - Only a thread that marked itself finished is joined. That mark is the
//!   last time the thread takes a lock of its output, so a join only waits for
//!   the thread's return and cannot deadlock. A join on a thread that still
//!   runs could: a "reconnect" handler that stops the output holds the lock of
//!   that signal, and an older attempt can be waiting for it.
//! - A stop waits until there is no current attempt ([`Reconnects::
//!   wait_current`]), as the C did, and not for an older one. On an attempt's
//!   own thread the current attempt can be that thread, and it does not wait
//!   for itself.
//! - A thread holds a counted reference to the table, so a destroy cannot free
//!   the table under it. The destroy waits until every thread is joined
//!   ([`Reconnects::wait_all`]) before it frees the output.
//!
//! [`StopWord`] is the one-stop-at-a-time guard (#6491) on one word (#7032),
//! and [`Inside`] tells a destroy that the calling thread is still inside the
//! output, so that it must not free it there.

use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use obs_util::ffi::tsan;
use obs_util::platform::{CLong, CLongAtomic};

/// The stack of a reconnect thread: glibc's default for `pthread_create()`,
/// and at least the default of every other host. It runs the plugin's start.
const STACK_BYTES: usize = 8 * 1024 * 1024;

/// `OBS_OUTPUT_STOP_RUNNING` of `obs-internal.h`.
pub const STOP_RUNNING: CLong = 1;
/// `OBS_OUTPUT_STOP_FORCED_PENDING`, set only together with [`STOP_RUNNING`].
pub const STOP_FORCED_PENDING: CLong = 2;

/// The word that lets one stop of an output run at a time (#6491).
#[derive(Clone, Copy)]
pub struct StopWord<'a>(&'a CLongAtomic);

impl<'a> StopWord<'a> {
    /// The guard on `word`.
    pub fn new(word: &'a CLongAtomic) -> Self {
        Self(word)
    }

    /// Takes the guard: true when no stop was running.
    pub fn begin(self) -> bool {
        todo!("#7705")
    }

    /// Marks a forced stop pending for the running stop. True when that stop
    /// had ended before the mark: the mark took the guard, and the caller runs
    /// the pending stop.
    pub fn defer_forced(self) -> bool {
        todo!("#7705")
    }

    /// Ends the stop that holds the guard: true when a forced stop came in,
    /// which the caller runs next, still holding it. When false, this was the
    /// stop's last access to the output (#7032).
    pub fn end(self) -> bool {
        todo!("#7705")
    }

    /// No stop runs.
    pub fn idle(self) -> bool {
        todo!("#7705")
    }
}

/// Where the C fields of the output that copy the table live. Each call runs
/// under the table's lock, and only while a thread is in the table, so before
/// the destroy frees the output.
pub trait Mirror: Send + Sync {
    /// `output->reconnect_threads_running`: the threads not joined yet.
    fn set_running(&self, threads: usize);
    /// `output->reconnect_thread_active`: there is a current attempt.
    fn set_active(&self, active: bool);
    /// `output->reconnect_thread`: the handle of the current attempt.
    fn set_thread(&self, thread: &JoinHandle<()>);
}

/// One reconnect thread, by the order it was created in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AttemptId(u64);

struct Attempt {
    id: AttemptId,
    /// Taken by the one that joins it.
    handle: Option<JoinHandle<()>>,
    finished: bool,
}

#[derive(Default)]
struct Table {
    attempts: Vec<Attempt>,
    current: Option<AttemptId>,
    created: u64,
}

/// The reconnect threads of one output.
pub struct Reconnects<M> {
    mirror: M,
    table: Mutex<Table>,
    changed: Condvar,
}

thread_local! {
    /// The attempt this thread is, with the address of its table.
    static ATTEMPT: Cell<Option<(usize, AttemptId)>> = const { Cell::new(None) };
    /// The outputs this thread is inside of ([`Inside`]).
    static INSIDE: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

impl<M: Mirror + 'static> Reconnects<M> {
    /// No thread yet.
    pub fn new(mirror: M) -> Self {
        Self {
            mirror,
            table: Mutex::new(Table::default()),
            changed: Condvar::new(),
        }
    }

    /// Runs `attempt` on a new thread, which becomes the current one. When it
    /// returned, the thread marks itself finished and runs `reap_later`, which
    /// must have [`Self::reap`] run on another thread. False when the thread
    /// could not be created.
    pub fn start(
        self: &Arc<Self>,
        attempt: impl FnOnce() + Send + 'static,
        reap_later: impl FnOnce(Arc<Self>) + Send + 'static,
    ) -> bool {
        let _ = (attempt, reap_later);
        todo!("#7705")
    }

    /// For a stop, after it signalled the stop event: waits until there is no
    /// current attempt, then joins the threads that finished. Returns at once
    /// on the current attempt's own thread.
    pub fn wait_current(&self) {
        todo!("#7705")
    }

    /// Joins every finished thread that nobody joins yet.
    pub fn reap(&self) {
        todo!("#7705")
    }

    /// For a destroy: waits until every thread finished and is joined. Not on
    /// a thread of this output: see [`Inside`].
    pub fn wait_all(&self) {
        todo!("#7705")
    }
}

/// Marks the calling thread as inside an output: on its reconnect thread, or
/// in a running stop. A handler or a plugin that releases the last reference
/// there would destroy the output under its own caller; the destroy asks
/// [`Inside::is`] and leaves itself to the destruction queue.
pub struct Inside(());

impl Inside {
    /// Until the value is dropped, on this thread.
    pub fn enter(output: usize) -> Self {
        let _ = output;
        todo!("#7705")
    }

    /// This thread is inside `output`.
    pub fn is(output: usize) -> bool {
        let _ = output;
        todo!("#7705")
    }
}
