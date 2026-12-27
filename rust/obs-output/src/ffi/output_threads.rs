//! The owner of an output's reconnect threads, end-capture threads and stop
//! guard (#7705), behind the `void *state` slot of `struct obs_output`. `obs_output_create()`
//! allocates the [`State`], the last step of `obs_output_destroy()` frees it.
//!
//! An output that libobs did not create has no state (a NULL slot: a struct a
//! test built). It has no threads, and its guard is the C word `stop_state`,
//! which an output with a state never uses.
//!
//! `reconnect_thread`, `reconnect_thread_active`, `reconnect_threads_running`,
//! `end_data_capture_thread_active` and `end_data_capture_thread_joinable` are
//! copies for the unchanged C tests. Only
//! this module writes them, and nothing here reads them.
//! `ci/test_output_thread_access.py` lists who may name these fields. The
//! copies go when Rust tests replace the C cases that read them (#7705).
use core::ffi::{c_char, c_int, c_void};
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use obs_util::ffi::task::os_task_queue_queue_task;
use obs_util::ffi::tsan;
use obs_util::platform::{CLong, CLongAtomic};

use super::output_end_data_capture::EndCaptureThreads;
use super::output_end_data_capture_threads::{run_end_thread, run_shutdown_thread};
use crate::output_end_data_capture::EndThreadStart;
use crate::output_threads::{
    Answers, EndMirror, EndStart, EndThreads, HandOver, Mirror, Reconnects, StopCode,
    StopCodeField, StopWord, User, Users, inside_any,
};

/// `struct obs_output_threads_fields` of
/// `libobs/obs-output-threads-fields.c.h`: where the output's fields are.
#[repr(C)]
#[derive(Clone, Copy)]
struct Fields {
    state: *mut *mut c_void,
    stop_state: *const CLongAtomic,
    threads_running: *const CLongAtomic,
    thread_active: *const AtomicBool,
    reconnect_thread: *mut c_void,
    end_thread_active: *const AtomicBool,
    end_thread_joinable: *const AtomicBool,
}

/// `LOG_ERROR` of `util/base.h`.
const LOG_ERROR: c_int = 100;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
    fn obs_output_threads_fields(output: *mut c_void, fields: *mut Fields);
    fn obs_task_queue_destruction() -> *mut c_void;
}

/// The C copies of one output.
pub(crate) struct FieldMirror(Fields);

// SAFETY: the pointers name fields of one output. The tables call the mirror
// only under their lock: `Reconnects` only while a thread is in the table, and
// `EndThreads` only for a caller with a live output or on a thread that is not
// joined. The destroy waits for both before it frees the output.
unsafe impl Send for FieldMirror {}
// SAFETY: as above.
unsafe impl Sync for FieldMirror {}

// SAFETY (every method): see the `Send` impl; the C tests read the two flags
// with `os_atomic_*`.
impl Mirror for FieldMirror {
    fn set_running(&self, threads: usize) {
        // SAFETY: see the impl.
        let field = unsafe { &*self.0.threads_running };
        tsan::release(field);
        field.store(CLong::try_from(threads).unwrap_or(CLong::MAX), SeqCst);
    }
    fn set_active(&self, active: bool) {
        // SAFETY: see the impl.
        let field = unsafe { &*self.0.thread_active };
        tsan::release(field);
        field.store(active, SeqCst);
    }
    #[cfg(unix)]
    fn set_thread(&self, thread: &JoinHandle<()>) {
        use std::os::unix::thread::{JoinHandleExt, RawPthread};
        // SAFETY: see the impl; the field is a `pthread_t`.
        unsafe {
            self.0
                .reconnect_thread
                .cast::<RawPthread>()
                .write(thread.as_pthread_t());
        }
    }
    /// The field is a w32-pthreads handle, which a Rust thread does not have.
    /// Only a Linux test reads it.
    #[cfg(not(unix))]
    fn set_thread(&self, _: &JoinHandle<()>) {}
}

impl EndMirror for FieldMirror {
    /// The only writer of the two fields in the hybrid.
    fn copy(&self, joinable: bool, active: bool) {
        for (field, value) in [
            (self.0.end_thread_joinable, joinable),
            (self.0.end_thread_active, active),
        ] {
            // SAFETY: see the `Send` impl.
            let field = unsafe { &*field };
            tsan::release(field);
            field.store(value, SeqCst);
        }
    }
}

/// What `output->state` points to.
struct State {
    stop: CLongAtomic,
    end_threads: Arc<EndThreads<FieldMirror>>,
    reconnects: Arc<Reconnects<FieldMirror>>,
    users: Arc<Users<Left>>,
    answers: Answers,
    code: StopCode,
}

/// # Safety
/// `output` is live.
unsafe fn fields(output: *mut c_void) -> Fields {
    let mut fields = Fields {
        state: ptr::null_mut(),
        stop_state: ptr::null(),
        threads_running: ptr::null(),
        thread_active: ptr::null(),
        reconnect_thread: ptr::null_mut(),
        end_thread_active: ptr::null(),
        end_thread_joinable: ptr::null(),
    };
    // SAFETY: the output is the caller's live one.
    unsafe { obs_output_threads_fields(output, &raw mut fields) };
    fields
}

/// # Safety
/// `output` is live while the result is used.
unsafe fn state<'a>(output: *mut c_void) -> Option<&'a State> {
    // SAFETY: the slot is NULL or the box of `create()`, which only `free()`
    // takes, as the destroy's last step but one.
    unsafe { (*fields(output).state).cast::<State>().as_ref() }
}

/// Gives a new output its state.
///
/// # Safety
/// `output` is live, zeroed and has no state.
pub(crate) unsafe fn create(output: *mut c_void) {
    // SAFETY: the output is the caller's live one.
    let fields = unsafe { fields(output) };
    let state = Box::new(State {
        stop: CLongAtomic::new(0),
        end_threads: Arc::new(EndThreads::new(FieldMirror(fields))),
        reconnects: Arc::new(Reconnects::new(FieldMirror(fields))),
        users: Arc::default(),
        answers: Answers::default(),
        code: StopCode::default(),
    });
    // SAFETY: as above; the slot is this module's.
    unsafe { *fields.state = Box::into_raw(state).cast() };
}

/// Frees the state, with no thread and no stop left.
///
/// # Safety
/// The caller destroys `output`, after [`wait_done`].
pub(crate) unsafe fn free(output: *mut c_void) {
    // SAFETY: the output is live until the destroy's next step.
    let slot = unsafe { fields(output) }.state;
    // SAFETY: the slot is NULL or the box of `create()`, taken once.
    let state = unsafe { ptr::replace(slot, ptr::null_mut()) }.cast::<State>();
    if !state.is_null() {
        // SAFETY: as above.
        drop(unsafe { Box::from_raw(state) });
    }
}

/// The output's stop guard.
///
/// # Safety
/// `output` is live while the result is used.
pub(crate) unsafe fn stop_word<'a>(output: *mut c_void) -> StopWord<'a> {
    // SAFETY: the caller keeps the output live.
    let word = match unsafe { state(output) } {
        Some(state) => &state.stop,
        // SAFETY: as above.
        None => unsafe { &*fields(output).stop_state },
    };
    StopWord::new(word)
}

/// Who answers the output's stops (#7927). None for an output without a state,
/// whose stops go as in the C.
///
/// # Safety
/// `output` is live while the result is used.
pub(crate) unsafe fn answers<'a>(output: *mut c_void) -> Option<&'a Answers> {
    // SAFETY: the caller keeps the output live.
    unsafe { state(output) }.map(|state| &state.answers)
}

/// `output->stop_code` through the private adapters of the live C.
pub(crate) struct StopCodeOf(*mut c_void);

impl StopCodeField for StopCodeOf {
    fn get(&mut self) -> i32 {
        // SAFETY: stop_code() handed out a live output.
        unsafe { super::output_stop_signal::obs_output_stop_signal_stop_code(self.0) }
    }
    fn set(&mut self, value: i32) {
        // SAFETY: as in get().
        unsafe {
            super::output_signal_stop::obs_output_signal_stop_entry_set_stop_code(self.0, value)
        }
    }
}

/// The lock and rules of the output's `stop_code` (#7884), and the field. None
/// for an output without a state, which writes the field as the C did.
///
/// # Safety
/// `output` is live while the result is used.
pub(crate) unsafe fn stop_code<'a>(output: *mut c_void) -> Option<(&'a StopCode, StopCodeOf)> {
    // SAFETY: the caller keeps the output live.
    unsafe { state(output) }.map(|state| (&state.code, StopCodeOf(output)))
}

/// The output is about to be started. A reconnect attempt belongs to the start
/// before it, and to a stop since.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn started(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    if let Some(state) = unsafe { state(output) }
        && !state.reconnects.on_attempt()
    {
        state.answers.started();
    }
}

/// Waits until the calling stop holds the guard (#7577).
///
/// # Safety
/// As for [`stop_word`].
pub(crate) unsafe fn take_stop(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    let word = unsafe { stop_word(output) };
    while !word.begin() {
        thread::sleep(Duration::from_millis(1));
    }
}

/// The output's end-capture threads. None for an output without a state.
///
/// # Safety
/// `output` is live while the result is used.
unsafe fn end_threads<'a>(output: *mut c_void) -> Option<&'a Arc<EndThreads<FieldMirror>>> {
    // SAFETY: the caller keeps the output live.
    unsafe { state(output) }.map(|state| &state.end_threads)
}

/// The end-capture threads for one end of a capture (#7903): those of the
/// output's state. Without a state no thread starts, and the end works on its
/// caller's thread.
#[derive(Default)]
pub(crate) struct Owned(
    /// While this end may start a thread and did not yet.
    Option<EndStart<FieldMirror>>,
);

// SAFETY (every method): the trait's contract, a live output.
impl EndCaptureThreads for Owned {
    unsafe fn may_start(&mut self, output: *mut c_void) {
        // SAFETY: see the impl.
        self.0 = unsafe { end_threads(output) }.and_then(EndThreads::start);
    }
    fn starts_none(&mut self) {
        self.0 = None;
    }
    unsafe fn claim_shutdown(&mut self, output: *mut c_void) -> bool {
        // SAFETY: see the impl.
        self.0 = unsafe { end_threads(output) }.and_then(EndThreads::claim_shutdown);
        self.0.is_some()
    }
    unsafe fn join(&mut self, output: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { obs_output_join_end_threads(output) };
    }
    unsafe fn start_shutdown(&mut self, output: *mut c_void) {
        let ended = OnThread(output);
        if let Some(start) = self.0.take() {
            // Without a thread the encoders stay initialized, as in the C.
            // SAFETY: see `OnThread`.
            start.spawn(|thread| {
                thread.spawn(move || unsafe { run_shutdown_thread(ended.output()) })
            });
        }
    }
    unsafe fn start_end(&mut self, output: *mut c_void) -> EndThreadStart {
        // SAFETY: see the impl.
        let Some(threads) = (unsafe { end_threads(output) }) else {
            return EndThreadStart::Refused;
        };
        let start = self.0.take();
        if start.is_some() {
            // The thread, or run_end() without one, takes this over.
            // SAFETY: see the impl.
            unsafe { announce_end_thread(output) };
        }
        let ended = OnThread(output);
        threads.start_end(start, |thread| {
            // SAFETY: see `OnThread`.
            thread.spawn(move || unsafe { run_end_thread(ended.output()) })
        })
    }
    unsafe fn run_end(&mut self, output: *mut c_void) {
        // SAFETY: see the impl.
        unsafe { run_end_thread(output) };
    }
}

/// The last step of an end, on its thread or on its caller's.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn end_finished(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    if let Some(threads) = unsafe { end_threads(output) } {
        threads.finish();
    }
}

/// `data_capture_ending(output)` of `obs-output.c.h`: an end of the output's
/// capture still works.
///
/// # Safety
/// `output` is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_data_capture_ending(output: *const c_void) -> bool {
    // SAFETY: the caller keeps the output live.
    unsafe { end_threads(output.cast_mut()) }.is_some_and(|threads| threads.ending())
}

/// For a destroy, before its join: no end thread starts any more (#7705). Waits
/// for one that another caller is about to start and publish (#7903).
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn close_and_wait_end_threads(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    if let Some(threads) = unsafe { end_threads(output) } {
        threads.close();
        threads.wait_published();
    }
}

/// `join_end_data_capture_thread(output)` of `obs-output.c.h`: joins every
/// end-capture thread, running or finished, that nobody joins yet (#2063). One
/// that another caller joins, or is about to start, is not waited for.
///
/// # Safety
/// `output` is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_join_end_threads(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    if let Some(threads) = unsafe { end_threads(output) } {
        threads.join();
    }
}

/// The outputs that were left to their last user and are not on the
/// destruction queue yet, for `obs_shutdown()`.
static LEFT: Mutex<usize> = Mutex::new(0);
static LEFT_CHANGED: Condvar = Condvar::new();

fn change_left(change: impl FnOnce(usize) -> usize) {
    let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
    tsan::acquire(&LEFT);
    *left = change(*left);
    tsan::release(&LEFT);
    LEFT_CHANGED.notify_all();
}

/// An output without a reference, off the core list, that its last user has
/// destroyed.
pub(crate) struct Left(*mut c_void);

// SAFETY: nobody else destroys the output.
unsafe impl Send for Left {}

impl HandOver for Left {
    fn hand_over(self) {
        // SAFETY: the output is live and nobody uses it any more.
        // `obs_shutdown()` waits for `LEFT`, so the queue is live as well.
        unsafe { queue_task(super::output_destroy::obs_output_destroy, self.0) };
        change_left(|left| left.saturating_sub(1));
    }
}

/// One use of an output. An output without a state has no users to count.
pub(crate) type Using = Option<User<Left>>;

/// # Safety
/// `output` is NULL or live while the result is used.
unsafe fn users<'a>(output: *mut c_void) -> Option<&'a Arc<Users<Left>>> {
    if output.is_null() {
        return None;
    }
    // SAFETY: the caller keeps the output live.
    unsafe { state(output) }.map(|state| &state.users)
}

/// For a function that sends a signal, or lets the plugin send one, and uses
/// the output afterwards: until the result is dropped, a last release leaves
/// the destroy to the last such use (#7919).
///
/// # Safety
/// `output` is NULL or live.
pub(crate) unsafe fn call(output: *mut c_void) -> Using {
    // SAFETY: the caller's.
    unsafe { users(output) }.map(Users::call)
}

/// An end thread for `output` is about to be created.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn announce_end_thread(output: *mut c_void) {
    // SAFETY: the caller's.
    if let Some(users) = unsafe { users(output) } {
        users.announce_end_thread();
    }
}

/// The calling thread does the work of an end thread.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn end_thread(output: *mut c_void) -> Using {
    // SAFETY: the caller's.
    unsafe { users(output) }.map(Users::end_thread)
}

/// Runs `start` on a reconnect thread, unless the output is ending.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn attempt_start(output: *mut c_void, start: impl FnOnce()) {
    // SAFETY: the caller's.
    match unsafe { users(output) } {
        Some(users) => {
            if let Some(_using) = users.attempt() {
                start();
            }
        }
        None => start(),
    }
}

/// For the destroy: true when a user of the output is left to do it. `unlist`
/// takes the output off the core list, before another thread may destroy it.
///
/// # Safety
/// `output` is NULL or live, and the caller has the last reference. After true
/// it is the last user's.
pub(crate) unsafe fn leave_to_last(output: *mut c_void, unlist: impl FnOnce()) -> bool {
    // SAFETY: the caller's.
    let Some(users) = (unsafe { users(output) }) else {
        return false;
    };
    unlist();
    // Before the last user can take it.
    change_left(|left| left + 1);
    if users.leave_to_last(Left(output)).is_none() {
        return true;
    }
    change_left(|left| left.saturating_sub(1));
    false
}

/// For `obs_shutdown()`, before it waits for the destruction queue: until each
/// output that was left to its last user is on that queue. Not on a thread
/// that is inside an output, which would wait for itself: a shutdown in a
/// handler is not supported, as in the C.
#[unsafe(no_mangle)]
pub extern "C" fn obs_output_wait_left_to_users() {
    if inside_any() {
        return;
    }
    let left = LEFT_CHANGED
        .wait_while(
            LEFT.lock().unwrap_or_else(PoisonError::into_inner),
            |left| *left != 0,
        )
        .unwrap_or_else(PoisonError::into_inner);
    tsan::acquire(&LEFT);
    drop(left);
}

/// For `obs_shutdown()`: true, with an error logged, on a thread that is
/// inside an output. The shutdown's wait for the output's stops and users
/// would wait for this thread, forever, and free the core under it after
/// that (#7878).
#[unsafe(no_mangle)]
pub extern "C" fn obs_output_refuse_shutdown_inside() -> bool {
    if !inside_any() {
        return false;
    }
    // SAFETY: a literal format without arguments.
    unsafe {
        blog(
            LOG_ERROR,
            c"obs_shutdown: called from inside an output (its stop or one of its signal handlers); refused, the core keeps running".as_ptr(),
        );
    }
    true
}

/// For a stop, which signalled the stop event: waits for the current attempt.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn wait_current_attempt(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    if let Some(state) = unsafe { state(output) } {
        state.reconnects.wait_current();
    }
}

/// A live output on its way to a thread.
struct OnThread(*mut c_void);

// SAFETY: the destroy waits for the thread before it frees the output.
unsafe impl Send for OnThread {}

impl OnThread {
    /// Moves the whole value into the closure, not only its pointer.
    fn output(self) -> *mut c_void {
        self.0
    }
}

/// Runs a reconnect attempt on a thread of its own. False when there is none.
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn start_attempt(output: *mut c_void) -> bool {
    // SAFETY: the caller keeps the output live.
    let Some(state) = (unsafe { state(output) }) else {
        return false;
    };
    let attempted = OnThread(output);
    state.reconnects.start(
        move || {
            let output = attempted.output();
            // SAFETY: see `OnThread`.
            unsafe { super::output_reconnect_thread::run_attempt(output) };
        },
        reap_later,
    )
}

/// The finished thread cannot join itself: a task on the destruction queue
/// does, unless a stop or the destroy comes first.
fn reap_later(reconnects: Arc<Reconnects<FieldMirror>>) {
    unsafe extern "C" fn reap(param: *mut c_void) {
        // SAFETY: the `Arc` that `into_raw()` gave to this one task.
        let reconnects = unsafe { Arc::from_raw(param.cast::<Reconnects<FieldMirror>>()) };
        reconnects.reap();
    }
    let param = Arc::into_raw(reconnects).cast_mut().cast();
    // SAFETY: the thread is not joined yet, so its output is not destroyed
    // and the core, which outlives its outputs, still has the queue.
    unsafe { queue_task(reap, param) };
}

/// # Safety
/// The core is up; `param` is what `task` takes.
unsafe fn queue_task(task: unsafe extern "C" fn(*mut c_void), param: *mut c_void) {
    // SAFETY: the caller's; the queue is live as long as the core.
    unsafe { os_task_queue_queue_task(obs_task_queue_destruction().cast(), Some(task), param) };
}

/// `obs_output_destroy_entry_wait_stop_done()`, for the destroy and for
/// `obs_shutdown()`: waits until no stop of the output runs (#6678), then
/// until every reconnect thread is joined (#7015).
///
/// # Safety
/// `output` is live, and the calling thread is not inside it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_destroy_entry_wait_stop_done(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    let word = unsafe { stop_word(output) };
    while !word.idle() {
        thread::sleep(Duration::from_millis(1));
    }
    // SAFETY: as above.
    if let Some(state) = unsafe { state(output) } {
        state.reconnects.wait_all();
    }
}
