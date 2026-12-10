//! `apply_monitoring_deduplication()` / `set_monitoring_duplication_source()`
//! (#6459), hidden in libobs (`obs-internal.h`, `rust-hidden.d`). What they
//! do is the safe core's ([`crate::audio_monitoring_dedup`]). The calldata
//! read is obs-callback's and the queue obs-core's own `obs_queue_task`,
//! called directly; the core's `monitoring_duplicating_source` stays C
//! behind the private adapter of
//! `libobs/obs-audio-monitoring-dedup-fields.c.h`. Both go through
//! [`Calls`], so the Tier 3 probe can run the same shim bodies over
//! recording stand-ins.
use core::ffi::{c_int, c_void};

use obs_callback::ffi::calldata::{calldata, calldata_get_data};

use crate::audio_monitoring_dedup::{self as dedup, Dedup};
use crate::core_setup_rules::TASK_AUDIO;
use crate::ffi::task_queue::{ObsTask, obs_queue_task};

unsafe extern "C" {
    fn obs_audio_monitoring_dedup_set_source(source: *mut c_void);
}

/// The two libobs calls the functions make.
pub trait Calls {
    /// `obs_queue_task(task_type, task, param, wait)`.
    ///
    /// # Safety
    /// As for `obs_queue_task()`: the core is initialized.
    unsafe fn queue_task(
        &mut self,
        task_type: c_int,
        task: ObsTask,
        param: *mut c_void,
        wait: bool,
    );
    /// `obs->audio.monitoring_duplicating_source = source`.
    ///
    /// # Safety
    /// The core is initialized; called on the audio thread.
    unsafe fn set_source(&mut self, source: *mut c_void);
}

/// libobs's own.
pub struct Libobs;

impl Calls for Libobs {
    unsafe fn queue_task(
        &mut self,
        task_type: c_int,
        task: ObsTask,
        param: *mut c_void,
        wait: bool,
    ) {
        // SAFETY: forwarded from this function's contract.
        unsafe { obs_queue_task(task_type, task, param, wait) }
    }

    unsafe fn set_source(&mut self, source: *mut c_void) {
        // SAFETY: forwarded from this function's contract.
        unsafe { obs_audio_monitoring_dedup_set_source(source) }
    }
}

/// The safe core's view of [`Calls`]: `task` is what the handler queues.
struct Bridge<'a, C> {
    calls: &'a mut C,
    task: ObsTask,
}

impl<C: Calls> Dedup for Bridge<'_, C> {
    type Source = *mut c_void;

    fn queue_store(&mut self, source: *mut c_void) {
        // SAFETY: the shims' callers guarantee an initialized core.
        unsafe { self.calls.queue_task(TASK_AUDIO, self.task, source, false) }
    }

    fn store(&mut self, source: *mut c_void) {
        // SAFETY: as in queue_store; the task runs on the audio thread.
        unsafe { self.calls.set_source(source) }
    }
}

/// `calldata_ptr(cd, "source")`: the pointer stored under `"source"`, NULL
/// when there is none or it has another size.
///
/// # Safety
/// `cd` is NULL or a valid calldata.
pub unsafe fn calldata_source(cd: *const calldata) -> *mut c_void {
    let mut source: *mut c_void = core::ptr::null_mut();
    // SAFETY: the caller guarantees `cd`; the name is NUL-terminated and
    // `source` is writable for a pointer's size.
    unsafe {
        calldata_get_data(
            cd,
            c"source".as_ptr(),
            (&raw mut source).cast(),
            size_of::<*mut c_void>(),
        );
    }
    source
}

/// `apply_monitoring_deduplication()` over `calls`, queueing `task`.
///
/// # Safety
/// `cd` is NULL or a valid calldata; the core is initialized for `calls`.
pub unsafe fn apply_monitoring_deduplication_with<C: Calls>(
    calls: &mut C,
    task: ObsTask,
    cd: *const calldata,
) {
    // SAFETY: forwarded from this function's contract.
    let source = unsafe { calldata_source(cd) };
    dedup::apply(&mut Bridge { calls, task }, source);
}

/// `set_monitoring_duplication_source()` over `calls`.
///
/// # Safety
/// The core is initialized for `calls`.
pub unsafe fn set_monitoring_duplication_source_with<C: Calls>(calls: &mut C, param: *mut c_void) {
    dedup::store(&mut Bridge { calls, task: None }, param);
}

/// # Safety
/// As for the C task: the core is initialized; run on the audio thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn set_monitoring_duplication_source(param: *mut c_void) {
    // SAFETY: the caller's contract, passed through.
    unsafe { set_monitoring_duplication_source_with(&mut Libobs, param) }
}

/// # Safety
/// As for the C handler: `cd` is NULL or a valid calldata and the core is
/// initialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn apply_monitoring_deduplication(_ignored: *mut c_void, cd: *mut calldata) {
    // SAFETY: the caller's contract, passed through.
    unsafe {
        apply_monitoring_deduplication_with(
            &mut Libobs,
            Some(set_monitoring_duplication_source),
            cd,
        )
    }
}
