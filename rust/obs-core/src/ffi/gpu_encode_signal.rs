//! `obs_gpu_encode_signal_*` (#7707): the hidden entries of
//! `libobs/obs-video-gpu-encode-signal.c.h` that a mix's render
//! (`obs-video.c.h`), its GPU encode thread (`obs-video-gpu-encode.c.h`) and
//! the texture encoders' stops (`obs-gpu-encode-start-stop.c.h`) call. The
//! signals are [`crate::gpu_encode_signal::EncodeSignal`], owned by a `Box`
//! behind the opaque `struct gpu_encode_signal *`.
//!
//! NULL does nothing, and its wait returns false at once, as in the C. The
//! Rust signal is never NULL from `create()` (the C returned NULL when it
//! had no semaphore or event).
use crate::gpu_encode_signal::EncodeSignal;

/// `struct gpu_encode_signal`, opaque to C.
pub struct GpuEncodeSignal(EncodeSignal);

/// # Safety
/// `signal` is NULL or comes from [`obs_gpu_encode_signal_create`] and is
/// not destroyed.
unsafe fn get<'a>(signal: *const GpuEncodeSignal) -> Option<&'a EncodeSignal> {
    // SAFETY: the caller's contract.
    unsafe { signal.as_ref() }.map(|signal| &signal.0)
}

/// `obs_gpu_encode_signal_create()`: idle, not stopped, no post. Never NULL.
#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_encode_signal_create() -> *mut GpuEncodeSignal {
    Box::into_raw(Box::new(GpuEncodeSignal(EncodeSignal::new())))
}

/// `obs_gpu_encode_signal_destroy()`. NULL does nothing.
///
/// # Safety
/// `signal` is NULL or comes from [`obs_gpu_encode_signal_create`], is not
/// destroyed, and no other call on it runs or follows.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_signal_destroy(signal: *mut GpuEncodeSignal) {
    if !signal.is_null() {
        // SAFETY: the caller's contract: the `Box` of `create()`, last use.
        drop(unsafe { Box::from_raw(signal) });
    }
}

/// `obs_gpu_encode_signal_post()`: one more frame for the thread.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_signal_post(signal: *const GpuEncodeSignal) {
    // SAFETY: the caller's contract.
    if let Some(signal) = unsafe { get(signal) } {
        signal.post();
    }
}

/// `obs_gpu_encode_signal_wait()`: takes the next post; false once the
/// thread is to stop, and at once for NULL.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_signal_wait(signal: *const GpuEncodeSignal) -> bool {
    // SAFETY: the caller's contract.
    unsafe { get(signal) }.is_some_and(EncodeSignal::wait)
}

/// `obs_gpu_encode_signal_stop()`: tells the thread to stop and wakes it.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_signal_stop(signal: *const GpuEncodeSignal) {
    // SAFETY: the caller's contract.
    if let Some(signal) = unsafe { get(signal) } {
        signal.stop();
    }
}

/// `obs_gpu_encode_signal_busy()`: the thread encodes a frame.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_signal_busy(signal: *const GpuEncodeSignal) {
    // SAFETY: the caller's contract.
    if let Some(signal) = unsafe { get(signal) } {
        signal.busy();
    }
}

/// `obs_gpu_encode_signal_idle()`: the thread is done with the frame.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_signal_idle(signal: *const GpuEncodeSignal) {
    // SAFETY: the caller's contract.
    if let Some(signal) = unsafe { get(signal) } {
        signal.idle();
    }
}

/// `obs_gpu_encode_signal_wait_idle()`: returns once the thread is idle.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_signal_wait_idle(signal: *const GpuEncodeSignal) {
    // SAFETY: the caller's contract.
    if let Some(signal) = unsafe { get(signal) } {
        signal.wait_idle();
    }
}
