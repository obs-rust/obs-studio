//! `obs_gpu_encode_thread_start/join` (#7707): the hidden entries of
//! `libobs/obs-video-gpu-encode-thread.c.h` that a mix's GPU encode start
//! and stop (`obs-video-gpu-encode.c.h`) call. The thread is
//! [`crate::gpu_encode_thread::EncodeThread`], owned by a `Box` behind the
//! opaque `struct gpu_encode_thread_handle *`; the body is the C function
//! and its parameter.
//!
//! NULL joins nothing, as the C's unset `gpu_encode_thread_initialized` did.
use core::ffi::c_void;

use crate::gpu_encode_thread::EncodeThread;

/// `gpu_encode_thread_fn`.
pub type ThreadFn = unsafe extern "C" fn(param: *mut c_void) -> *mut c_void;

/// `struct gpu_encode_thread_handle`, opaque to C.
pub struct GpuEncodeThread(EncodeThread);

/// The C function and its parameter, called once on the new thread.
struct CBody {
    body: ThreadFn,
    param: *mut c_void,
}

// SAFETY: `obs_gpu_encode_thread_start()`'s caller hands over a function
// that runs on a new thread with its parameter, as `pthread_create()` did.
unsafe impl Send for CBody {}

impl CBody {
    /// # Safety
    /// As for [`obs_gpu_encode_thread_start`].
    unsafe fn call(self) {
        // SAFETY: the caller's contract; the return value is dropped, as
        // `pthread_join(thread, NULL)` dropped it.
        unsafe { (self.body)(self.param) };
    }
}

/// `obs_gpu_encode_thread_start()`: runs `body(param)` on a new thread.
/// NULL when no thread could be started.
///
/// # Safety
/// `body(param)` may be called on another thread, as by `pthread_create()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_thread_start(
    body: ThreadFn,
    param: *mut c_void,
) -> *mut GpuEncodeThread {
    let body = CBody { body, param };
    // SAFETY: the caller's contract.
    match EncodeThread::start(move || unsafe { body.call() }) {
        Some(thread) => Box::into_raw(Box::new(GpuEncodeThread(thread))),
        None => core::ptr::null_mut(),
    }
}

/// `obs_gpu_encode_thread_join()`: returns once the body has returned, and
/// frees the handle. NULL does nothing.
///
/// # Safety
/// `thread` is NULL or comes from [`obs_gpu_encode_thread_start`] and is not
/// joined yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_thread_join(thread: *mut GpuEncodeThread) {
    if !thread.is_null() {
        // SAFETY: the caller's contract: the `Box` of `start()`, last use.
        let thread = unsafe { Box::from_raw(thread) };
        thread.0.join();
    }
}
