//! The owner of an output's reconnect threads and stop guard (#7705), behind
//! the `void *state` slot of `struct obs_output`. `obs_output_create()`
//! allocates the [`State`], the last step of `obs_output_destroy()` frees it.
//!
//! An output that libobs did not create has no state (a NULL slot: a struct a
//! test built). It has no reconnect threads, and its guard is the C word
//! `stop_state`, which an output with a state never uses.
//!
//! `reconnect_thread`, `reconnect_thread_active` and
//! `reconnect_threads_running` are copies for the unchanged C tests. Only
//! this module writes them, and nothing here reads them.
//! `ci/test_output_thread_access.py` lists who may name these fields. The
//! copies go when Rust tests replace the C cases that read them (#7705).
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use obs_util::ffi::task::os_task_queue_queue_task;
use obs_util::ffi::tsan;
use obs_util::platform::{CLong, CLongAtomic};

use crate::output_threads::{EndStart, EndThreads, Inside, Mirror, Reconnects, StopWord};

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
}

unsafe extern "C" {
    fn obs_output_threads_fields(output: *mut c_void, fields: *mut Fields);
    fn obs_task_queue_destruction() -> *mut c_void;
    fn obs_output_end_data_capture_entry_store_end_thread(
        output: *mut c_void,
        thread: *const EndThread,
    );
    fn obs_output_end_data_capture_entry_take_end_thread(
        output: *mut c_void,
        thread: *mut EndThread,
    ) -> bool;
    fn obs_output_end_data_capture_entry_join_taken(thread: *const EndThread);
}

/// Room for the `pthread_t` of an end-capture thread, which only the adapter
/// (`libobs/obs-output-end-data-capture-fields.c.h`) reads.
#[repr(C)]
pub(crate) struct EndThread([usize; 2]);

impl EndThread {
    /// No thread was created yet.
    pub(crate) const NONE: Self = Self([0; 2]);
}

/// The C copies of one output.
struct FieldMirror(Fields);

// SAFETY: the pointers name fields of one output. The table calls the mirror
// only under its lock and only while a thread is in the table; the destroy
// waits for an empty table before it frees the output.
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

/// What `output->state` points to.
struct State {
    stop: CLongAtomic,
    end_threads: Arc<EndThreads<EndThread>>,
    reconnects: Arc<Reconnects<FieldMirror>>,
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
        end_threads: Arc::default(),
        reconnects: Arc::new(Reconnects::new(FieldMirror(fields))),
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

/// The output's end-capture threads. None for an output without a state, which
/// one thread uses, as a test does.
///
/// # Safety
/// `output` is live while the result is used.
pub(crate) unsafe fn end_threads<'a>(
    output: *mut c_void,
) -> Option<&'a Arc<EndThreads<EndThread>>> {
    // SAFETY: the caller keeps the output live.
    unsafe { state(output) }.map(|state| &state.end_threads)
}

/// The end thread in the C fields, which nobody else joins then.
///
/// # Safety
/// `output` is live.
unsafe fn take_end_thread(output: *mut c_void) -> Option<EndThread> {
    let mut thread = EndThread::NONE;
    // SAFETY: the caller keeps the output live; the adapter writes one handle.
    unsafe { obs_output_end_data_capture_entry_take_end_thread(output, &raw mut thread) }
        .then_some(thread)
}

/// Puts a created end thread into the C fields, where the next join finds it.
///
/// # Safety
/// `output` is live; `thread` was created and not published.
pub(crate) unsafe fn publish_end_thread(
    output: *mut c_void,
    start: Option<EndStart<EndThread>>,
    thread: &EndThread,
) {
    // SAFETY: the caller's.
    let store = || unsafe { obs_output_end_data_capture_entry_store_end_thread(output, thread) };
    match start {
        // SAFETY: the caller keeps the output live.
        Some(start) => start.publish(|| unsafe { take_end_thread(output) }, store),
        None => store(),
    }
}

/// For a destroy, before its join: waits for an end thread that another caller
/// is about to start and publish (#7903).
///
/// # Safety
/// `output` is live.
pub(crate) unsafe fn wait_end_threads_published(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    if let Some(threads) = unsafe { end_threads(output) } {
        threads.wait_published();
    }
}

/// `join_end_data_capture_thread(output)` of `obs-output.c.h`: joins every
/// published end-capture thread, running or finished, that nobody joins yet
/// (#2063). One that another caller joins, or has not published, is not waited
/// for.
///
/// # Safety
/// `output` is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_join_end_threads(output: *mut c_void) {
    // SAFETY: the caller keeps the output live.
    let field = || unsafe { take_end_thread(output) };
    // SAFETY: as above.
    let taken = match unsafe { end_threads(output) } {
        Some(threads) => threads.take(field),
        None => field().into_iter().collect(),
    };
    for thread in &taken {
        // SAFETY: the handle was taken, so it is joined once.
        unsafe { obs_output_end_data_capture_entry_join_taken(thread) };
    }
}

/// The calling thread is inside `output` until the result is dropped.
pub(crate) fn enter(output: *mut c_void) -> Inside {
    Inside::enter(output.addr())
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
struct Attempted(*mut c_void);

// SAFETY: the destroy waits for the thread before it frees the output.
unsafe impl Send for Attempted {}

impl Attempted {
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
    let attempted = Attempted(output);
    state.reconnects.start(
        move || {
            let output = attempted.output();
            let _inside = enter(output);
            // SAFETY: see `Attempted`.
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

/// The calling thread is inside `output`: on its reconnect thread, or in a
/// running stop. It must not free the output there.
pub(crate) fn is_inside(output: *mut c_void) -> bool {
    Inside::is(output.addr())
}

/// Destroys the output on the destruction queue.
///
/// # Safety
/// `output` is live and off the core list, and the caller has the last use
/// of it.
pub(crate) unsafe fn destroy_later(output: *mut c_void) {
    // SAFETY: the caller hands the output over.
    unsafe { queue_task(super::output_destroy::obs_output_destroy, output) };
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
