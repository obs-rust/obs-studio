//! `obs_gpu_encode_sync_create/begin/wait_predecessor/done/destroy` (#7707):
//! the hidden entries of `libobs/obs-video-gpu-encode-sync.c.h` that the GPU
//! encode thread's jobs (`obs-video-gpu-encode.c.h`) call. The hand-off is
//! [`crate::gpu_encode_sync::FrameSync`], owned by a `Box` behind the opaque
//! `struct gpu_encode_sync *`.
use crate::gpu_encode_sync::FrameSync;

/// `struct gpu_encode_sync`, opaque to C.
pub struct GpuEncodeSync(FrameSync);

/// `obs_gpu_encode_sync_create()`: a hand-off for a frame of no jobs. Never
/// NULL (the C returned NULL when it had no mutex).
#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_encode_sync_create() -> *mut GpuEncodeSync {
    Box::into_raw(Box::new(GpuEncodeSync(FrameSync::new())))
}

/// # Safety
/// `sync` is NULL or comes from [`obs_gpu_encode_sync_create`] and is not
/// destroyed.
unsafe fn get<'a>(sync: *const GpuEncodeSync) -> Option<&'a FrameSync> {
    // SAFETY: the caller's contract.
    unsafe { sync.as_ref() }.map(|sync| &sync.0)
}

/// `obs_gpu_encode_sync_begin()`: a frame of `jobs` jobs, none done.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_sync_begin(sync: *const GpuEncodeSync, jobs: usize) {
    // SAFETY: the caller's contract.
    if let Some(sync) = unsafe { get(sync) } {
        sync.begin(jobs);
    }
}

/// `obs_gpu_encode_sync_wait_predecessor()`: returns once job
/// `job_index - 1` is done.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_sync_wait_predecessor(
    sync: *const GpuEncodeSync,
    job_index: usize,
) {
    // SAFETY: the caller's contract.
    if let Some(sync) = unsafe { get(sync) } {
        sync.wait_predecessor(job_index);
    }
}

/// `obs_gpu_encode_sync_done()`: marks job `job_index` done.
///
/// # Safety
/// As for [`get`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_sync_done(sync: *const GpuEncodeSync, job_index: usize) {
    // SAFETY: the caller's contract.
    if let Some(sync) = unsafe { get(sync) } {
        sync.done(job_index);
    }
}

/// `obs_gpu_encode_sync_destroy()`.
///
/// # Safety
/// `sync` is NULL or comes from [`obs_gpu_encode_sync_create`], is not
/// destroyed, and no other call on it runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_sync_destroy(sync: *mut GpuEncodeSync) {
    if !sync.is_null() {
        // SAFETY: the caller's contract: the `Box` of `create()`.
        drop(unsafe { Box::from_raw(sync) });
    }
}
