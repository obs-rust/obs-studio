//! C ABI for `libobs/obs-wait-for-queued-destroys.c.h`: the drain of the
//! core's destruction task queue.
//!
//! The core field and the two queue calls are already exposed by other C
//! adapters, so this module declares them again privately and forwards to
//! them: `obs_task_queue_destruction()` (`obs-task-queue-fields.c.h`) for
//! `obs->destruction_task_thread`, and `os_task_queue_inside()` /
//! `os_task_queue_wait()` (`obs-util`).
//!
//! `obs_wait_for_queued_destroys()` is declared in `obs-internal.h` without
//! `EXPORT`, so the shim stays hidden (`rust-hidden.d`).
use crate::wait_for_queued_destroys::{Host, wait_for_queued_destroys};
use core::ffi::c_void;

unsafe extern "C" {
    fn obs_task_queue_destruction() -> *mut c_void;
    fn os_task_queue_inside(queue: *mut c_void) -> bool;
    fn os_task_queue_wait(queue: *mut c_void) -> bool;
}

/// The core's [`Host`] over those C entry points.
struct Seam;

impl Host for Seam {
    type Queue = *mut c_void;

    fn destruction_queue(&mut self) -> *mut c_void {
        // SAFETY: reads obs->destruction_task_thread; the core is initialized.
        unsafe { obs_task_queue_destruction() }
    }
    fn inside(&mut self, queue: *mut c_void) -> bool {
        // SAFETY: the queue the core read, passed back untouched.
        unsafe { os_task_queue_inside(queue) }
    }
    fn wait(&mut self, queue: *mut c_void) -> bool {
        // SAFETY: the queue the core read, passed back untouched.
        unsafe { os_task_queue_wait(queue) }
    }
}

/// Wait for the core's queued destroys, unless the caller already runs on
/// the destruction thread.
///
/// # Safety
/// OBS must be initialized: the core and its destruction queue are live, and
/// the queue outlives the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_wait_for_queued_destroys() {
    wait_for_queued_destroys(&mut Seam);
}
