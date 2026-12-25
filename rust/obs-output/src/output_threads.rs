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
//! [`EndThreads`] does the same for the end-capture threads, whose handle is
//! still a C field: one caller starts each (#7903), and none is lost.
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
        self.step(|word| {
            word.compare_exchange(0, STOP_RUNNING, SeqCst, SeqCst)
                .is_ok()
        })
    }

    /// One atomic step, told to ThreadSanitizer as the C `os_atomic_*` on the
    /// same word was (#3507): a destroy frees the output after the step that
    /// cleared the word.
    fn step<R>(self, op: impl FnOnce(&CLongAtomic) -> R) -> R {
        tsan::release(self.0);
        let result = op(self.0);
        tsan::acquire(self.0);
        result
    }

    /// Marks a forced stop pending for the running stop. True when that stop
    /// had ended before the mark: the mark took the guard, and the caller runs
    /// the pending stop.
    pub fn defer_forced(self) -> bool {
        self.step(|word| word.swap(STOP_RUNNING | STOP_FORCED_PENDING, SeqCst) == 0)
    }

    /// Ends the stop that holds the guard: true when a forced stop came in,
    /// which the caller runs next, still holding it. When false, this was the
    /// stop's last access to the output (#7032).
    pub fn end(self) -> bool {
        // One read-modify-write decides, so that a forced stop that comes in
        // later finds the word clear and takes it itself.
        self.step(|word| {
            let next = |state| {
                if state & STOP_FORCED_PENDING == 0 {
                    0
                } else {
                    STOP_RUNNING
                }
            };
            word.try_update(SeqCst, SeqCst, |state| Some(next(state)))
                .is_ok_and(|state| next(state) != 0)
        })
    }

    /// No stop runs.
    pub fn idle(self) -> bool {
        let idle = self.0.load(SeqCst) == 0;
        tsan::acquire(self.0);
        idle
    }
}

/// Who starts an output's end-capture thread, and the handles that the C
/// field has no room for (#7903). `T` is a handle.
///
/// The lock is held for a look and a store, never while a thread is started
/// or joined or a handler runs: a "deactivate" handler on the thread that one
/// caller joins may wait for another caller here. Only a destroy waits, in
/// [`Self::wait_published`].
pub struct EndThreads<T> {
    table: Mutex<EndTable<T>>,
    published: Condvar,
}

struct EndTable<T> {
    /// The [`EndStart`]s that exist: threads that may be about to start, or
    /// that started and are in nobody's list yet.
    starting: usize,
    /// One of them starts the shutdown thread of an inactive output, and has
    /// not marked it active yet.
    #[allow(dead_code)]
    shutdown_claimed: bool,
    /// Handles that a later one took the field from before anyone joined them.
    displaced: Vec<T>,
}

impl<T> Default for EndThreads<T> {
    fn default() -> Self {
        Self {
            table: Mutex::new(EndTable {
                starting: 0,
                shutdown_claimed: false,
                displaced: Vec::new(),
            }),
            published: Condvar::new(),
        }
    }
}

impl<T> EndThreads<T> {
    fn lock(&self) -> MutexGuard<'_, EndTable<T>> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// As [`Reconnects::with_table`].
    fn with_table<R>(&self, f: impl FnOnce(&mut EndTable<T>) -> R) -> R {
        let mut table = self.lock();
        tsan::acquire(&self.table);
        let result = f(&mut table);
        tsan::release(&self.table);
        result
    }

    /// The caller may be about to start an end thread. It asks for this before
    /// the step that decides it, so that a destroy never misses the thread.
    pub fn start(self: &Arc<Self>) -> EndStart<T> {
        self.with_table(|table| table.starting += 1);
        EndStart(Arc::clone(self))
    }

    /// The caller is the one that starts the shutdown thread of an inactive
    /// output. None while an end thread runs, which `ending` tells, or while
    /// another caller is about to start that shutdown thread.
    pub fn claim_shutdown(self: &Arc<Self>, ending: impl FnOnce() -> bool) -> Option<EndStart<T>> {
        self.with_table(|table| {
            if ending() {
                return false;
            }
            table.shutdown_claimed = true;
            table.starting += 1;
            true
        })
        .then(|| EndStart(Arc::clone(self)))
    }

    /// Every published handle, for the caller alone to join. `field` takes the
    /// one in the C field.
    pub fn take(&self, field: impl FnOnce() -> Option<T>) -> Vec<T> {
        self.with_table(|table| {
            let mut handles = core::mem::take(&mut table.displaced);
            handles.extend(field());
            handles
        })
    }

    /// For a destroy: waits until every thread that was about to start is
    /// published, or did not start.
    pub fn wait_published(&self) {
        let table = self
            .published
            .wait_while(self.lock(), |_| false)
            .unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.table);
        drop(table);
    }
}

/// An end thread between the decision to start it and its publication. It
/// holds the table, which a destroy may free the output's reference to as soon
/// as this is dropped.
pub struct EndStart<T>(Arc<EndThreads<T>>);

impl<T> EndStart<T> {
    /// `mark` tells that an end thread runs, which ends the claim: the next
    /// caller sees the mark.
    pub fn mark_active(&self, mark: impl FnOnce()) {
        self.0.with_table(|table| {
            mark();
            table.shutdown_claimed = false;
        });
    }

    /// `store` puts the new handle into the C field. A capture that began and
    /// ended while a shutdown thread was started has a thread of its own:
    /// `field` takes the handle that is in the field, which is kept here.
    pub fn publish(self, field: impl FnOnce() -> Option<T>, store: impl FnOnce()) {
        self.0.with_table(|table| {
            // Stub: loses the handle that is in the field.
            drop(field());
            store();
        });
    }
}

impl<T> Drop for EndStart<T> {
    fn drop(&mut self) {
        self.0.with_table(|table| {
            table.starting = table.starting.saturating_sub(1);
            self.0.published.notify_all();
        });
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

impl Table {
    /// The handle of a finished thread that nobody joins yet.
    fn take_finished(&mut self) -> Option<(AttemptId, JoinHandle<()>)> {
        self.attempts
            .iter_mut()
            .filter(|a| a.finished)
            .find_map(|a| Some((a.id, a.handle.take()?)))
    }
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
        let threads = Arc::clone(self);
        // The lock is held until the handle is in the table, so the thread
        // cannot finish before that.
        self.with_table(|table| {
            table.created += 1;
            let id = AttemptId(table.created);
            // Before the thread exists, as the C did (#6503, #7015).
            self.mirror.set_running(table.attempts.len() + 1);
            self.mirror.set_active(true);
            let spawned = thread::Builder::new()
                .stack_size(STACK_BYTES)
                .spawn(move || {
                    ATTEMPT.set(Some((threads.address(), id)));
                    attempt();
                    threads.finish(id);
                    reap_later(threads);
                });
            let Ok(handle) = spawned else {
                table.current = None;
                self.mirror.set_active(false);
                self.mirror.set_running(table.attempts.len());
                return false;
            };
            self.mirror.set_thread(&handle);
            table.current = Some(id);
            table.attempts.push(Attempt {
                id,
                handle: Some(handle),
                finished: false,
            });
            true
        })
    }

    fn address(&self) -> usize {
        core::ptr::from_ref(self).addr()
    }

    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `f` under the lock. TSan does not see a Rust lock: it is told the
    /// order of the critical sections, as a `pthread_mutex_t` would give it
    /// (#3507).
    fn with_table<R>(&self, f: impl FnOnce(&mut Table) -> R) -> R {
        let mut table = self.lock();
        tsan::acquire(&self.table);
        let result = f(&mut table);
        tsan::release(&self.table);
        result
    }

    /// Waits until `done` holds.
    fn wait_until(&self, done: impl Fn(&Table) -> bool) {
        let table = self
            .changed
            .wait_while(self.lock(), |table| !done(table))
            .unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.table);
        drop(table);
    }

    /// The last time the thread of `id` takes the lock.
    fn finish(&self, id: AttemptId) {
        self.with_table(|table| {
            if let Some(attempt) = table.attempts.iter_mut().find(|a| a.id == id) {
                attempt.finished = true;
            }
            // The attempt may have started the next one, whose flag it is
            // then (#6503).
            if table.current == Some(id) {
                table.current = None;
                self.mirror.set_active(false);
            }
            self.changed.notify_all();
        });
    }

    /// For a stop, after it signalled the stop event: waits until there is no
    /// current attempt, then joins the threads that finished. Returns at once
    /// on the current attempt's own thread.
    pub fn wait_current(&self) {
        let own = match ATTEMPT.get() {
            Some((table, id)) if table == self.address() => Some(id),
            _ => None,
        };
        self.wait_until(|table| table.current.is_none() || table.current == own);
        self.reap();
    }

    /// Joins every finished thread that nobody joins yet.
    pub fn reap(&self) {
        while let Some((id, handle)) = self.with_table(Table::take_finished) {
            // An `Err` is a panic of the attempt, which was already reported.
            let _ = handle.join();
            self.with_table(|table| {
                table.attempts.retain(|a| a.id != id);
                self.mirror.set_running(table.attempts.len());
                self.changed.notify_all();
            });
        }
    }

    /// For a destroy: waits until every thread finished and is joined. Not on
    /// a thread of this output: see [`Inside`].
    pub fn wait_all(&self) {
        self.wait_until(|table| table.attempts.iter().all(|a| a.finished));
        self.reap();
        // Another caller may still join some.
        self.wait_until(|table| table.attempts.is_empty());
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
        INSIDE.with_borrow_mut(|outputs| outputs.push(output));
        Self(())
    }

    /// This thread is inside `output`.
    pub fn is(output: usize) -> bool {
        INSIDE.with_borrow(|outputs| outputs.contains(&output))
    }
}

impl Drop for Inside {
    /// The values of one thread nest, so the last one entered ends first.
    fn drop(&mut self) {
        INSIDE.with_borrow_mut(|outputs| outputs.pop());
    }
}
