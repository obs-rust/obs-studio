//! `obs_gpu_encode_pool_create/ensure/run/destroy` (#7707): the hidden
//! entries of `libobs/obs-video-gpu-encode-pool.c.h` that the GPU encode
//! thread (`obs-video-gpu-encode.c.h`) calls. The pool is
//! [`crate::gpu_encode_pool::Pool`], owned by a `Box` behind the opaque
//! `struct gpu_encode_pool *`; the job is the C callback and its parameter.
use core::ffi::c_void;
use std::sync::Arc;

use crate::gpu_encode_pool::{Job, Pool};

/// `gpu_encode_pool_job_t`.
pub type JobFn = unsafe extern "C" fn(param: *mut c_void, index: usize);

/// `struct gpu_encode_pool`, opaque to C.
pub struct GpuEncodePool(Pool);

/// What a worker names its thread, as the C worker did.
fn name_worker() {
    // SAFETY: a static C string.
    unsafe {
        obs_util::ffi::threading::os_set_thread_name(c"obs gpu encode worker".as_ptr());
    }
}

/// The C callback and its parameter, called from the pool's threads.
struct CJob {
    job: JobFn,
    param: *mut c_void,
}

// SAFETY: `obs_gpu_encode_pool_run()`'s caller hands the pool a callback
// that may run on any thread with its parameter, and the parameter outlives
// the run: `Pool::run()` returns only after every call has returned, and the
// worker drops its `Arc` before it signals the end of its job.
unsafe impl Send for CJob {}
// SAFETY: as for `Send`; the calls of one run are made at the same time, as
// the C made them.
unsafe impl Sync for CJob {}

impl CJob {
    /// # Safety
    /// As for `obs_gpu_encode_pool_run()`.
    unsafe fn call(&self, index: usize) {
        // SAFETY: the caller's contract; `param` lives for the whole run.
        unsafe { (self.job)(self.param, index) };
    }
}

/// `obs_gpu_encode_pool_create()`: a pool without workers.
#[unsafe(no_mangle)]
pub extern "C" fn obs_gpu_encode_pool_create() -> *mut GpuEncodePool {
    Box::into_raw(Box::new(GpuEncodePool(Pool::new(name_worker))))
}

/// `obs_gpu_encode_pool_ensure()`: whether the pool has `workers` workers.
///
/// # Safety
/// `pool` comes from [`obs_gpu_encode_pool_create`], is not destroyed, and
/// only one thread uses it at a time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_pool_ensure(
    pool: *mut GpuEncodePool,
    workers: usize,
) -> bool {
    // SAFETY: the caller's contract.
    let Some(pool) = (unsafe { pool.as_mut() }) else {
        return false;
    };
    pool.0.ensure(workers)
}

/// `obs_gpu_encode_pool_run()`: `job(param, 0)` here, `job(param, i)` on
/// worker `i - 1`, returning once every call has returned.
///
/// # Safety
/// As for [`obs_gpu_encode_pool_ensure`]; `job` may be called with `param`
/// on any thread while this call runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_pool_run(
    pool: *mut GpuEncodePool,
    count: usize,
    job: Option<JobFn>,
    param: *mut c_void,
) {
    // SAFETY: the caller's contract.
    let (Some(pool), Some(job)) = (unsafe { pool.as_mut() }, job) else {
        return;
    };
    let call = CJob { job, param };
    let job: Job = Arc::new(move |index| {
        // SAFETY: the caller's contract.
        unsafe { call.call(index) };
    });
    let _ = pool.0.run(count, &job);
}

/// `obs_gpu_encode_pool_destroy()`: stops and joins every worker.
///
/// # Safety
/// `pool` is NULL or comes from [`obs_gpu_encode_pool_create`], is not
/// destroyed, and no other call on it runs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_pool_destroy(pool: *mut GpuEncodePool) {
    if !pool.is_null() {
        // SAFETY: the caller's contract: the `Box` of `create()`.
        drop(unsafe { Box::from_raw(pool) });
    }
}
