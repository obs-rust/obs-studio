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
//! [`EndThreads`] does the same for the end-capture threads: one caller starts
//! each (#7903), and none is lost. A thread's handle is in the table before the
//! thread can finish.
//!
//! [`StopWord`] is the one-stop-at-a-time guard (#6491) on one word (#7032).
//! [`Users`] keeps a destroy away from an output that a call is still inside
//! of (#7919), and [`Answers`] has each stop answered with one "stop" (#7927).

use std::cell::{Cell, RefCell};
use std::io;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle, ThreadId};

use obs_util::ffi::tsan;
use obs_util::platform::{CLong, CLongAtomic};

use crate::output_end_data_capture::EndThreadStart;
use crate::output_reconnect::OBS_OUTPUT_SUCCESS;

/// The stack of an output's threads: glibc's default for `pthread_create()`,
/// and at least the default of every other host. They run plugin code.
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

/// The C fields of the output that copy [`EndThreads`]. Each call runs under
/// the table's lock, on a live output.
pub trait EndMirror: Send + Sync {
    /// `output->end_data_capture_thread_joinable`: there is a thread that
    /// nobody joined, and `output->end_data_capture_thread_active`: an end
    /// thread still works. Nothing in the hybrid reads either.
    ///
    /// `joinable` is written first. A C test waits until `active` is false and
    /// may then look for the thread, so a thread that finished must already be
    /// visible as joinable.
    fn copy(&self, joinable: bool, active: bool);
}

/// The end-capture threads of one output: who starts one (#7903), which run,
/// and the handles until somebody joins them.
///
/// The lock is held for a look and a store, and while a thread is created, so
/// that a thread cannot finish before its handle is in the table. It is never
/// held while a thread is joined or a handler runs: a "deactivate" handler on
/// the thread that one caller joins may wait for another caller here. Only a
/// destroy waits, in [`Self::wait_published`].
pub struct EndThreads<M> {
    mirror: M,
    table: Mutex<EndTable>,
    published: Condvar,
}

#[derive(Default)]
struct EndTable {
    /// The destroy is past its stop, and joins only what is counted or
    /// published by now.
    closed: bool,
    /// The [`EndStart`]s that exist: threads that may be about to start.
    starting: usize,
    /// One of them starts the shutdown thread of an inactive output.
    shutdown_claimed: bool,
    /// Ends that still work, on a thread or on their caller's.
    working: usize,
    /// The threads that nobody joins yet, running or finished. More than one
    /// when a capture began and ended while a shutdown thread was started.
    threads: Vec<JoinHandle<()>>,
}

impl<M: EndMirror + 'static> EndThreads<M> {
    /// No thread yet.
    pub fn new(mirror: M) -> Self {
        Self {
            mirror,
            table: Mutex::default(),
            published: Condvar::new(),
        }
    }

    /// The caller may be about to start an end thread. It asks for this before
    /// the step that decides it, so that a destroy never misses the thread.
    /// None after [`Self::close`]: the caller does the thread's work itself.
    pub fn start(self: &Arc<Self>) -> Option<EndStart<M>> {
        self.with_table(|table| {
            if !table.closed {
                table.starting += 1;
            }
            !table.closed
        })
        .then(|| EndStart(Arc::clone(self), false))
    }

    /// The caller is the one that starts the shutdown thread of an inactive
    /// output. None while an end works, while another caller is about to start
    /// that shutdown thread, or after [`Self::close`].
    pub fn claim_shutdown(self: &Arc<Self>) -> Option<EndStart<M>> {
        self.with_table(|table| {
            if table.closed || table.shutdown_claimed || table.working != 0 {
                return false;
            }
            table.shutdown_claimed = true;
            table.starting += 1;
            true
        })
        .then(|| EndStart(Arc::clone(self), true))
    }

    /// For a destroy, after its stop and before [`Self::wait_published`]: no
    /// thread starts any more. One that was about to start still does.
    pub fn close(&self) {
        self.with_table(|table| table.closed = true);
    }

    /// For a destroy: waits until every thread that was about to start did, or
    /// will not.
    pub fn wait_published(&self) {
        let table = self
            .published
            .wait_while(self.lock(), |table| table.starting != 0)
            .unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.table);
        drop(table);
    }
}

impl<M: EndMirror> EndThreads<M> {
    fn lock(&self) -> MutexGuard<'_, EndTable> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// As [`Reconnects::with_table`].
    fn with_table<R>(&self, f: impl FnOnce(&mut EndTable) -> R) -> R {
        let mut table = self.lock();
        tsan::acquire(&self.table);
        let result = f(&mut table);
        tsan::release(&self.table);
        result
    }

    fn copy(&self, table: &EndTable) {
        self.mirror
            .copy(!table.threads.is_empty(), table.working != 0);
    }

    /// An end still works.
    pub fn ending(&self) -> bool {
        self.with_table(|table| table.working != 0)
    }

    /// The end of a running capture: on the thread of `create`, as in
    /// [`EndStart::spawn`], or without one on the calling thread, which then
    /// does the work and calls [`Self::finish`]. `start` is None after
    /// [`Self::close`].
    pub fn start_end(
        &self,
        start: Option<EndStart<M>>,
        create: impl FnOnce(thread::Builder) -> io::Result<JoinHandle<()>>,
    ) -> EndThreadStart {
        let Some(start) = start else {
            self.with_table(|table| {
                table.working += 1;
                self.copy(table);
            });
            return EndThreadStart::Refused;
        };
        if start.create(create, true) {
            EndThreadStart::Started
        } else {
            EndThreadStart::Failed
        }
    }

    /// The last step of an end. Its thread is joinable by now, and does not
    /// take the lock again.
    pub fn finish(&self) {
        self.with_table(|table| {
            table.working = table.working.saturating_sub(1);
            self.copy(table);
        });
    }

    /// Joins every thread, running or finished, that nobody joins yet. One
    /// that another caller joins, or is about to start, is not waited for. A
    /// handler on an end thread can come here: that thread stays in the table
    /// for the next caller, as it cannot join itself.
    pub fn join(&self) {
        let own = thread::current().id();
        let taken: Vec<_> = self.with_table(|table| {
            let taken = table
                .threads
                .extract_if(.., |thread| thread.thread().id() != own)
                .collect();
            self.copy(table);
            taken
        });
        for thread in taken {
            // An `Err` is a panic of the thread, which was already reported.
            let _ = thread.join();
        }
    }
}

/// An end thread that its caller is about to start. It holds the table, which
/// a destroy may free the output's reference to as soon as this is dropped.
///
/// A token from [`EndThreads::claim_shutdown`] owns the shutdown claim:
/// consuming it in [`Self::spawn`] or [`EndThreads::start_end`] clears the
/// claim, and dropping it unused cancels the claim so a later end can take it.
/// A token from [`EndThreads::start`] never clears a shutdown claim.
pub struct EndStart<M: EndMirror>(Arc<EndThreads<M>>, bool);

impl<M: EndMirror> EndStart<M> {
    /// Spawns the thread that `create` makes of the builder. Its work ends with
    /// [`EndThreads::finish`]. False when none could be created, and then
    /// nobody does the work.
    pub fn spawn(self, create: impl FnOnce(thread::Builder) -> io::Result<JoinHandle<()>>) -> bool {
        self.create(create, false)
    }

    /// The end counts as working from before the thread exists, which also ends
    /// the claim. Without a thread it still does when the caller does the work
    /// (`or_here`): it must not look finished in between.
    fn create(
        mut self,
        create: impl FnOnce(thread::Builder) -> io::Result<JoinHandle<()>>,
        or_here: bool,
    ) -> bool {
        let shutdown = self.1;
        self.1 = false;
        let threads = &self.0;
        threads.with_table(|table| {
            if shutdown {
                table.shutdown_claimed = false;
            }
            table.working += 1;
            threads.copy(table);
            let spawned = create(thread::Builder::new().stack_size(STACK_BYTES));
            let started = spawned.is_ok();
            match spawned {
                Ok(thread) => table.threads.push(thread),
                Err(_) if or_here => {}
                Err(_) => table.working -= 1,
            }
            threads.copy(table);
            started
        })
    }
}

impl<M: EndMirror> Drop for EndStart<M> {
    fn drop(&mut self) {
        self.0.with_table(|table| {
            if self.1 {
                table.shutdown_claimed = false;
            }
            table.starting = table.starting.saturating_sub(1);
            self.0.published.notify_all();
        });
    }
}

/// Who sends the "stop" of an output's stop, once (#7927).
///
/// A plugin's stop may only set a flag, and answer with its next packet. An
/// output whose connection dropped gets no packet, so libobs answers for it:
/// the stop itself, or the end thread when the capture still ends as the stop
/// looks. Whoever comes last does it, and nobody waits for the other. A plugin
/// that answers later, on a thread of its own, is not heard twice.
///
/// A connection that drops while the output is told to stop does not reconnect
/// (#7880): [`Self::reconnect`] looks for a stop and marks the output as
/// reconnecting in one step, so either the stop sees the reconnect or the
/// reconnect sees the stop. It then has the same "stop" to send, and leaves it
/// to a stop that still runs.
///
/// A start waits for the stopping event and not for the stop, which may still
/// be inside the plugin. The record then stays that stop's until it settles;
/// everyone else sees an output with no stop.
///
/// A plugin that answers with its next packet never does so for an output of
/// which nothing ran (#8298). Such a stop stays in progress, as in the C, but
/// the next start and the destroy do not wait for its end:
/// [`Self::has_no_end`].
///
/// Each function is one step under the lock, which is not held while a signal
/// is sent.
#[derive(Default)]
pub struct Answers {
    stop: Mutex<LastStop>,
}

/// The stop asked for since the output was started.
#[derive(Default)]
struct LastStop {
    answer: Answer,
    /// The thread it is on between [`Answers::ask`] and [`Answers::settle`].
    running: Option<ThreadId>,
    /// The output was started again meanwhile.
    restarted: bool,
    /// By the stop's own thread.
    handed_on: bool,
    /// A reconnect was given up for it while it ran.
    dropped: bool,
    /// The capture is ending for a first reconnect that has not looked for a
    /// stop yet (#8048).
    coming: bool,
    /// Nothing of the output ran when the stop reset the stopping event, so
    /// nothing signals it again (#8298).
    no_end: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Answer {
    /// No stop.
    #[default]
    None,
    /// A stop, with no "stop" so far.
    Asked,
    /// The end thread sends the "stop".
    Owed,
    /// The plugin ended the capture with a "stop".
    ByPlugin,
    /// libobs sent the "stop", or is about to.
    ByLibobs,
}

/// What becomes of a first reconnect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconnect {
    /// The output is marked as reconnecting.
    Begun,
    /// A stop came first. `finish` tells that the caller sends its "stop".
    Refused { finish: bool },
}

impl LastStop {
    /// No stop concerns the calling thread's end of a capture: none came, or
    /// the output was started since and only the stop's own thread is still at
    /// it.
    fn over(&self) -> bool {
        self.answer == Answer::None
            || (self.restarted && (self.handed_on || self.running != Some(thread::current().id())))
    }

    fn settle(&mut self, ending: impl FnOnce() -> bool) -> bool {
        match self.answer {
            Answer::Asked | Answer::Owed => {
                let owed = ending();
                self.answer = if owed { Answer::Owed } else { Answer::ByLibobs };
                !owed
            }
            Answer::None | Answer::ByPlugin | Answer::ByLibobs => false,
        }
    }
}

impl Answers {
    /// As [`Reconnects::with_table`].
    fn with_stop<R>(&self, f: impl FnOnce(&mut LastStop) -> R) -> R {
        let mut stop = self.stop.lock().unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.stop);
        let result = f(&mut stop);
        tsan::release(&self.stop);
        result
    }

    /// The output starts, not for a reconnect: the last stop is over, or is
    /// only to settle.
    pub fn started(&self) {
        self.with_stop(|stop| {
            stop.coming = false;
            stop.no_end = false;
            if stop.running.is_none() {
                stop.answer = Answer::None;
                return;
            }
            stop.restarted = true;
            // A handler of the stop started it: from here on, what this thread
            // ends is the new capture.
            stop.handed_on |= stop.running == Some(thread::current().id());
        });
    }

    /// The running stop resets the stopping event. A start that came before
    /// that is one it stops as well. `idle` tells that nothing of the output
    /// runs that could end this stop.
    pub fn resets_event(&self, idle: bool) {
        self.with_stop(|stop| {
            stop.restarted = false;
            // A first reconnect that is about to look sees to the stop.
            stop.no_end = idle && !stop.coming;
        });
    }

    /// The next start, or the destroy, is about to wait for the stopping
    /// event: true, once, when the last stop has no end that signals it
    /// (#8298). The caller then signals it.
    pub fn has_no_end(&self) -> bool {
        self.with_stop(|stop| core::mem::take(&mut stop.no_end))
    }

    /// A stop begins, before it looks for a reconnect; [`Self::settle`] ends
    /// it. One that comes while another is in progress is about the same
    /// "stop".
    pub fn ask(&self, in_progress: bool) {
        self.with_stop(|stop| {
            if !in_progress || stop.answer == Answer::None {
                stop.answer = Answer::Asked;
            }
            stop.running = Some(thread::current().id());
            stop.restarted = false;
            stop.handed_on = false;
            stop.dropped = false;
        });
    }

    /// An end of a capture that already ended is asked for a "stop": true when
    /// it sends one. False after libobs answered the stop.
    pub fn by_plugin(&self) -> bool {
        self.with_stop(|stop| match stop.answer {
            _ if stop.over() => true,
            Answer::Asked | Answer::Owed => {
                stop.answer = Answer::ByPlugin;
                true
            }
            Answer::None | Answer::ByPlugin => true,
            Answer::ByLibobs => false,
        })
    }

    /// The plugin's stop returned, or was not called. True when the caller
    /// sends the "stop" of an output that waited to reconnect, or would have.
    /// False when it did not, when the plugin sent it, or when the end thread
    /// will: `ending` tells that the capture still ends, and the end thread
    /// asks [`Self::take_owed`] after it changed that.
    pub fn settle(&self, was_reconnecting: bool, ending: impl FnOnce() -> bool) -> bool {
        self.with_stop(|stop| {
            stop.running = None;
            let dropped = core::mem::take(&mut stop.dropped);
            let restarted = core::mem::take(&mut stop.restarted);
            // The start waited for the end of the capture that was stopped;
            // what may be ending now is the new one.
            let finish = (was_reconnecting || dropped) && stop.settle(|| !restarted && ending());
            if restarted {
                stop.answer = Answer::None;
            }
            finish
        })
    }

    /// The connection dropped, and the capture ends without a "stop". `begin`
    /// marks the output as reconnecting when no stop came since its start;
    /// `ending` is as for [`Self::settle`].
    pub fn reconnect(&self, begin: impl FnOnce(), ending: impl FnOnce() -> bool) -> Reconnect {
        self.with_stop(|stop| {
            stop.coming = false;
            if stop.over() {
                begin();
                return Reconnect::Begun;
            }
            // A running stop may still reset the stopping event, which has to
            // be signalled after that: it finishes this itself.
            stop.dropped = stop.running.is_some();
            Reconnect::Refused {
                finish: stop.running.is_none() && stop.settle(ending),
            }
        })
    }

    /// The connection dropped, and the capture is about to end for a first
    /// reconnect that [`Self::reconnect`] has not looked at yet (#8048).
    /// Until it looks, the output is neither active nor reconnecting.
    pub fn reconnect_coming(&self) {
        self.with_stop(|stop| stop.coming = true);
    }

    /// `obs_output_stop()` found the output neither active nor reconnecting:
    /// true when a reconnect is coming, whose stop this then is (#8048). The
    /// stop is recorded as asked for, so [`Self::reconnect`] refuses to start
    /// and sees to the "stop": the capture has ended already, and nothing
    /// else is left to stop. False when the reconnect looked first: it marked
    /// the output as reconnecting in the same step, and the caller sees that.
    ///
    /// A stop that is still in the plugin from before the last start keeps
    /// the record; this one then finds nothing, as before.
    pub fn stop_before_reconnect(&self) -> bool {
        self.with_stop(|stop| {
            if !stop.coming || stop.running.is_some() {
                return false;
            }
            if stop.over() {
                stop.answer = Answer::Asked;
                stop.restarted = false;
                stop.handed_on = false;
                stop.dropped = false;
            }
            true
        })
    }

    /// The end thread ended the capture: true when it sends the "stop".
    pub fn take_owed(&self) -> bool {
        self.with_stop(|stop| {
            let owed = stop.answer == Answer::Owed;
            if owed {
                stop.answer = Answer::ByLibobs;
            }
            owed
        })
    }
}

/// `output->stop_code`, the reason the next "stop" of an output carries. Its
/// value stays in the C field, which the C tests and the plugins' code paths
/// read; [`StopCode`] reads and writes it only under its lock.
pub trait StopCodeField {
    /// Read `output->stop_code`.
    fn get(&mut self) -> i32;
    /// `output->stop_code = value`.
    fn set(&mut self, value: i32);
}

/// The lock and the rules around `output->stop_code` (#7884).
///
/// The C wrote the field from the stop, the forced stop, the plugin's threads
/// and the reconnect thread without a lock, and the "stop" read it back some
/// steps later. Another thread's write in between replaced the reason: a
/// forced stop after the plugin's error made the "stop" say success, and a
/// reconnect attempt made a stop of a waiting output say "disconnected".
///
/// Here every write and the read are one step each under one lock, and the
/// read takes the reason, so each "stop" carries one. The rules, where the C
/// had the last write win:
///
/// - An error waits for its "stop": a success (the plugin's answer, or a
///   forced stop clearing the code) does not replace it. A later error does,
///   as in the C.
/// - An error that a reconnect took on does not wait for a "stop": the
///   reconnect's own code and a later success replace it, as in the C.
/// - A stop that finishes on its own, of an output that waited to reconnect
///   or had a delay to end, sets success for its "stop", and nothing replaces
///   it until that "stop" takes it.
/// - A start begins with no reason.
#[derive(Default)]
pub struct StopCode {
    flags: Mutex<Flags>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Flags {
    /// The field holds an error that waits for its "stop".
    error: bool,
    /// The field holds a stop's own success, until its "stop" takes it.
    fixed: bool,
}

impl StopCode {
    fn with_flags<R>(&self, f: impl FnOnce(&mut Flags) -> R) -> R {
        let mut flags = self.flags.lock().unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.flags);
        let result = f(&mut flags);
        tsan::release(&self.flags);
        result
    }

    /// The output starts (`obs_output_actual_start()`): no reason yet.
    pub fn start(&self, field: &mut impl StopCodeField) {
        self.with_flags(|flags| {
            *flags = Flags::default();
            field.set(OBS_OUTPUT_SUCCESS);
        });
    }

    /// The plugin stores `value` (`obs_output_signal_stop()`), or a
    /// reconnect that gave up stores its "disconnected".
    pub fn store(&self, field: &mut impl StopCodeField, value: i32) {
        self.with_flags(|flags| {
            if flags.fixed || (value == OBS_OUTPUT_SUCCESS && flags.error) {
                return;
            }
            field.set(value);
            flags.error = value != OBS_OUTPUT_SUCCESS;
        });
    }

    /// A reconnect starts and stores `value` (`output_reconnect()`): the
    /// error it took on goes to the reconnect, not to a "stop".
    pub fn reconnect(&self, field: &mut impl StopCodeField, value: i32) {
        self.with_flags(|flags| {
            if flags.fixed {
                return;
            }
            field.set(value);
            flags.error = false;
        });
    }

    /// A forced stop clears the code (`obs_output_force_stop()`).
    pub fn clear(&self, field: &mut impl StopCodeField) {
        self.store(field, OBS_OUTPUT_SUCCESS);
    }

    /// A stop that sends its own "stop" sets success for it.
    pub fn succeed(&self, field: &mut impl StopCodeField) {
        self.with_flags(|flags| {
            *flags = Flags {
                error: false,
                fixed: true,
            };
            field.set(OBS_OUTPUT_SUCCESS);
        });
    }

    /// The "stop" is built: its reason, and the field is reset to success,
    /// as the C did after the "stop", in the same step.
    pub fn take(&self, field: &mut impl StopCodeField) -> i32 {
        self.with_flags(|flags| {
            *flags = Flags::default();
            let value = field.get();
            field.set(OBS_OUTPUT_SUCCESS);
            value
        })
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
    /// The [`Users`] of the outputs this thread is inside of.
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

    /// The calling thread is one of these.
    pub fn on_attempt(&self) -> bool {
        ATTEMPT
            .get()
            .is_some_and(|(table, _)| table == self.address())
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
    /// a thread of this output: see [`Users::leave_to_last`].
    pub fn wait_all(&self) {
        self.wait_until(|table| table.attempts.iter().all(|a| a.finished));
        self.reap();
        // Another caller may still join some.
        self.wait_until(|table| table.attempts.is_empty());
    }
}

/// Who still uses an output (#7919). A signal handler may release the last
/// reference while the code that sent the signal still uses the output, so a
/// destroy asks [`Self::leave_to_last`] first. With a call inside, it only
/// leaves the output to the last user, which hands it over
/// ([`HandOver::hand_over`]). Nobody waits, so a handler may wait for the
/// destroy queue.
pub struct Users<T: HandOver> {
    table: Mutex<UserTable<T>>,
}

/// What the last user does with an output that was left to it.
pub trait HandOver {
    /// Has the output destroyed on another thread. Called without a lock.
    fn hand_over(self);
}

struct UserTable<T> {
    /// Calls that send a signal and use the output afterwards.
    calls: usize,
    /// End threads, from before they exist, and reconnect attempts in their
    /// start. A destroy from outside waits for these itself, as the C does.
    threads: usize,
    /// End threads in `threads` that did not run yet.
    announced: usize,
    /// The destroy came: no reconnect attempt starts any more.
    ending: bool,
    left: Option<T>,
}

impl<T: HandOver> Default for Users<T> {
    fn default() -> Self {
        Self {
            table: Mutex::new(UserTable {
                calls: 0,
                threads: 0,
                announced: 0,
                ending: false,
                left: None,
            }),
        }
    }
}

impl<T: HandOver> Users<T> {
    /// As [`Reconnects::with_table`].
    fn with_table<R>(&self, f: impl FnOnce(&mut UserTable<T>) -> R) -> R {
        let mut table = self.table.lock().unwrap_or_else(PoisonError::into_inner);
        tsan::acquire(&self.table);
        let result = f(&mut table);
        tsan::release(&self.table);
        result
    }

    fn address(&self) -> usize {
        core::ptr::from_ref(self).addr()
    }

    /// The calling thread uses the output until the result is dropped.
    fn user(self: &Arc<Self>, thread: bool) -> User<T> {
        INSIDE.with_borrow_mut(|outputs| outputs.push(self.address()));
        User {
            users: Arc::clone(self),
            thread,
        }
    }

    /// A call that sends signals begins.
    pub fn call(self: &Arc<Self>) -> User<T> {
        self.with_table(|table| table.calls += 1);
        self.user(false)
    }

    /// A reconnect attempt starts the output. None when the output is ending.
    pub fn attempt(self: &Arc<Self>) -> Option<User<T>> {
        self.with_table(|table| {
            if !table.ending {
                table.threads += 1;
            }
            !table.ending
        })
        .then(|| self.user(true))
    }

    /// An end thread is about to be created: it uses the output from now on.
    pub fn announce_end_thread(&self) {
        self.with_table(|table| {
            table.threads += 1;
            table.announced += 1;
        });
    }

    /// The end thread that [`Self::announce_end_thread`] was about runs, or
    /// its caller does its work. One that nobody announced counts from here.
    pub fn end_thread(self: &Arc<Self>) -> User<T> {
        self.with_table(|table| match table.announced.checked_sub(1) {
            Some(announced) => table.announced = announced,
            None => table.threads += 1,
        });
        self.user(true)
    }

    /// For a destroy. The output goes to its last user when a call is inside
    /// it, or when this thread is. Otherwise `output` comes back, and the
    /// caller destroys it now.
    pub fn leave_to_last(&self, output: T) -> Option<T> {
        let inside = INSIDE.with_borrow(|outputs| outputs.contains(&self.address()));
        self.with_table(|table| {
            table.ending = true;
            if table.calls == 0 && !inside {
                return Some(output);
            }
            table.left = Some(output);
            None
        })
    }
}

/// One use of an output, on the thread that made it.
pub struct User<T: HandOver> {
    users: Arc<Users<T>>,
    thread: bool,
}

impl<T: HandOver> Drop for User<T> {
    /// The uses of one thread nest, so the last one begun ends first.
    fn drop(&mut self) {
        INSIDE.with_borrow_mut(|outputs| outputs.pop());
        let left = self.users.with_table(|table| {
            let count = if self.thread {
                &mut table.threads
            } else {
                &mut table.calls
            };
            *count = count.saturating_sub(1);
            if table.calls == 0 && table.threads == 0 {
                table.left.take()
            } else {
                None
            }
        });
        if let Some(output) = left {
            output.hand_over();
        }
    }
}

/// The calling thread uses some output.
pub fn inside_any() -> bool {
    INSIDE.with_borrow(|outputs| !outputs.is_empty())
}
