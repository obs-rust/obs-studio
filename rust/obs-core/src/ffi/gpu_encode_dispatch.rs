//! `obs_gpu_encode_dispatch` (#7707): the hidden entry of
//! `libobs/obs-video-gpu-encode-dispatch.c.h` that the GPU encode thread
//! (`obs-video-gpu-encode.c.h`) calls once a frame. The steps are
//! [`crate::gpu_encode_dispatch::dispatch`]; the pool and the keyed-mutex
//! sync are the thread's, driven through their own entries
//! ([`super::gpu_encode_pool`], [`super::gpu_encode_sync`]) as the C did.
use std::ffi::c_void;
use std::ptr;

use super::gpu_encode_pool::{GpuEncodePool, obs_gpu_encode_pool_ensure, obs_gpu_encode_pool_run};
use super::gpu_encode_sync::{GpuEncodeSync, obs_gpu_encode_sync_begin};
use crate::gpu_encode_dispatch::{Frame, JobState, Plan, dispatch};

/// `run_job` of `struct gpu_encode_dispatch`.
pub type RunJobFn = unsafe extern "C" fn(*mut c_void, usize, *mut GpuEncodeSync, bool);

/// `struct gpu_encode_dispatch` (`libobs/obs-internal.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Dispatch {
    pub param: *mut c_void,
    pub num_jobs: usize,
    pub num_encoders: usize,
    pub lock_key: u64,
    pub shared_handle: bool,
    pub pool: *mut GpuEncodePool,
    pub sync: *mut GpuEncodeSync,
    pub job: Option<unsafe extern "C" fn(*mut c_void, usize) -> *mut JobState>,
    pub mark_shared: Option<unsafe extern "C" fn(*mut c_void)>,
    pub run_job: Option<RunJobFn>,
    pub send_off: Option<unsafe extern "C" fn(*mut c_void, usize)>,
}

struct Callbacks<'a> {
    d: &'a Dispatch,
    job: unsafe extern "C" fn(*mut c_void, usize) -> *mut JobState,
    spare: JobState,
}

/// A pooled job: `run_job` with the frame's sync, if any.
struct Pooled {
    param: *mut c_void,
    run_job: RunJobFn,
    sync: *mut GpuEncodeSync,
}

/// The pool's job: `run_job(param, index, sync, true)`.
///
/// # Safety
/// `param` is the [`Pooled`] of [`Callbacks::run_parallel`], alive for the
/// whole run.
unsafe extern "C" fn pool_job(param: *mut c_void, index: usize) {
    // SAFETY: the caller's contract.
    let pooled = unsafe { &*param.cast::<Pooled>() };
    // SAFETY: `obs_gpu_encode_dispatch()`'s caller's contract: run_job may be
    // called with its param on any thread during the run.
    unsafe { (pooled.run_job)(pooled.param, index, pooled.sync, true) };
}

impl Frame for Callbacks<'_> {
    fn job(&mut self, index: usize) -> &mut JobState {
        // SAFETY: the caller's contract: job() returns a valid state for
        // every index below num_jobs, which nothing else touches while the
        // reference lives (no callback runs during it).
        let state = unsafe { (self.job)(self.d.param, index) };
        // SAFETY: as above; a NULL state (a broken caller) reads and writes
        // a spare instead.
        unsafe { state.as_mut() }.unwrap_or(&mut self.spare)
    }

    fn mark_shared(&mut self) {
        if let Some(f) = self.d.mark_shared {
            // SAFETY: the caller's contract.
            unsafe { f(self.d.param) };
        }
    }

    fn ensure_workers(&mut self, workers: usize) -> bool {
        // SAFETY: the caller's contract: the thread's own pool, or NULL.
        unsafe { obs_gpu_encode_pool_ensure(self.d.pool, workers) }
    }

    fn begin_sync(&mut self, jobs: usize) {
        // SAFETY: the caller's contract: the thread's own sync, or NULL.
        unsafe { obs_gpu_encode_sync_begin(self.d.sync, jobs) };
    }

    fn run_parallel(&mut self, sync_active: bool) {
        let Some(run_job) = self.d.run_job else {
            return;
        };
        let mut pooled = Pooled {
            param: self.d.param,
            run_job,
            sync: if sync_active {
                self.d.sync
            } else {
                ptr::null_mut()
            },
        };
        // SAFETY: the caller's contract for the pool; `pooled` outlives the
        // run, which returns once every job has returned.
        unsafe {
            obs_gpu_encode_pool_run(
                self.d.pool,
                self.d.num_jobs,
                Some(pool_job),
                (&raw mut pooled).cast(),
            );
        }
    }

    fn run_job(&mut self, index: usize) {
        if let Some(f) = self.d.run_job {
            // SAFETY: the caller's contract.
            unsafe { f(self.d.param, index, ptr::null_mut(), false) };
        }
    }

    fn send_off(&mut self, index: usize) {
        if let Some(f) = self.d.send_off {
            // SAFETY: the caller's contract.
            unsafe { f(self.d.param, index) };
        }
    }
}

/// `obs_gpu_encode_dispatch()`: runs one frame's jobs and returns the key
/// the frame hands on. NULL returns 0; no `job` callback runs nothing and
/// returns the frame's key.
///
/// # Safety
/// `dispatch` is NULL or points to a valid dispatch whose callbacks may be
/// called with its `param`, `run_job` on any thread while the pool runs;
/// `job` returns a valid state for every index below `num_jobs`; `pool` and
/// `sync` are NULL or the calling thread's own, from their `create()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gpu_encode_dispatch(dispatch_ptr: *const Dispatch) -> u64 {
    // SAFETY: the caller's contract.
    let Some(d) = (unsafe { dispatch_ptr.as_ref() }) else {
        return 0;
    };
    let Some(job) = d.job else {
        return d.lock_key;
    };
    let plan = Plan {
        num_jobs: d.num_jobs,
        num_encoders: d.num_encoders,
        lock_key: d.lock_key,
        shared_handle: d.shared_handle,
        sync_ready: !d.sync.is_null(),
    };
    let mut frame = Callbacks {
        d,
        job,
        spare: JobState::default(),
    };
    dispatch(plan, &mut frame)
}
