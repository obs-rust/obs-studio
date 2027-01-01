//! Safe core of `libobs/obs-video-gpu-encode-dispatch.c.h` (#7707): one
//! frame's jobs of a mix's GPU encode thread.
//!
//! The thread picks the encoders that encode the frame, one job each, and
//! hands them to [`dispatch`]. It chains the keyed-mutex keys of the jobs:
//! job `j` locks the key job `j - 1` hands on (the frame's key for the
//! first) and is expected to hand on [`next_key`] of it. Then:
//!
//! - one job runs alone on the thread;
//! - several jobs are marked (who has a successor, who shares an output)
//!   and run on the pool when it has the workers and the frame can be
//!   synchronised (the thread has a keyed-mutex sync, or the texture has no
//!   shared handle); each job the pool left unsent is sent off after the
//!   join, in job order;
//! - otherwise they run in order on the thread, each locking the key the
//!   previous one actually handed on, unmarked.
//!
//! The frame then hands on the key of its last job; a frame with no job
//! hands on its own key.
//!
//! The same steps and calls as the C, in the same order; no difference.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// `struct gpu_encode_job_state` (`libobs/obs-internal.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobState {
    /// The key the job's encoder locks.
    pub lock_key: u64,
    /// The key it is expected to hand on.
    pub expected_next_key: u64,
    /// The key it did hand on (set by the job).
    pub actual_next_key: u64,
    /// The encoder returned a packet (set by the job).
    pub received: bool,
    /// The encode succeeded (set by the job).
    pub success: bool,
    /// The job's packet has been sent off.
    pub send_off_done: bool,
    /// Another job delivers to one of its outputs.
    pub shares_output: bool,
    /// ... and that output has no audio.
    pub shares_non_interleaved_output: bool,
    /// A later job of the frame waits for its key.
    pub has_successor: bool,
}

/// What the thread knows of the frame before its jobs run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The jobs of the frame.
    pub num_jobs: usize,
    /// Every encoder of the mix, also those that skip the frame.
    pub num_encoders: usize,
    /// The frame's keyed-mutex key.
    pub lock_key: u64,
    /// The frame's texture has a shared handle.
    pub shared_handle: bool,
    /// The thread has a keyed-mutex sync.
    pub sync_ready: bool,
}

/// The frame's jobs, as the thread runs them.
pub trait Frame {
    /// Job `index`'s state (`index < num_jobs`).
    fn job(&mut self, index: usize) -> &mut JobState;
    /// Sets `shares_output` and `shares_non_interleaved_output`.
    fn mark_shared(&mut self);
    /// Gives the pool `workers` workers; false when it cannot.
    fn ensure_workers(&mut self, workers: usize) -> bool;
    /// Starts the keyed-mutex hand-off of `jobs` jobs.
    fn begin_sync(&mut self, jobs: usize);
    /// Runs every job on the pool and returns after the join.
    fn run_parallel(&mut self, sync_active: bool);
    /// Runs job `index` on the thread, without the sync.
    fn run_job(&mut self, index: usize);
    /// Sends off job `index`'s packet.
    fn send_off(&mut self, index: usize);
}

/// The key an encoder hands on after locking `lock_key` as the
/// `lock_count`-th encoder taken of `num_encoders`: 0 for the last one,
/// `lock_key + 1` for any other (as `obs_encoder_gpu_gates_next_key()`), and
/// never `lock_key` itself, which would mean a discarded input: the last
/// encoder of a frame locked at 0 hands on 1.
#[must_use]
pub const fn next_key(lock_count: usize, num_encoders: usize, lock_key: u64) -> u64 {
    let key = if lock_count == num_encoders {
        0
    } else {
        lock_key.wrapping_add(1)
    };
    if key == lock_key {
        lock_key.wrapping_add(1)
    } else {
        key
    }
}

/// Runs the frame's jobs and returns the key the frame hands on.
pub fn dispatch<F: Frame>(plan: Plan, frame: &mut F) -> u64 {
    let num_jobs = plan.num_jobs;
    let mut lock_key = plan.lock_key;
    let mut key = plan.lock_key;
    for j in 0..num_jobs {
        key = next_key(j.wrapping_add(1), plan.num_encoders, key);
        let job = frame.job(j);
        job.lock_key = lock_key;
        job.expected_next_key = key;
        job.actual_next_key = key;
        lock_key = key;
    }

    match num_jobs {
        0 => key,
        1 => {
            frame.run_job(0);
            frame.job(0).actual_next_key
        }
        _ => run_several(plan, frame),
    }
}

fn run_several<F: Frame>(plan: Plan, frame: &mut F) -> u64 {
    let num_jobs = plan.num_jobs;
    let last = num_jobs.saturating_sub(1);
    for j in 0..num_jobs {
        frame.job(j).has_successor = j < last;
    }
    frame.mark_shared();

    let can_parallel = (plan.sync_ready || !plan.shared_handle) && frame.ensure_workers(last);
    if can_parallel {
        let sync_active = plan.shared_handle;
        if sync_active {
            frame.begin_sync(num_jobs);
        }
        frame.run_parallel(sync_active);
        for j in 0..num_jobs {
            if !frame.job(j).send_off_done {
                frame.send_off(j);
                frame.job(j).send_off_done = true;
            }
        }
        return frame.job(last).actual_next_key;
    }

    let mut key = plan.lock_key;
    for j in 0..num_jobs {
        let lock_key = key;
        key = next_key(j.wrapping_add(1), plan.num_encoders, key);
        {
            let job = frame.job(j);
            job.lock_key = lock_key;
            job.expected_next_key = key;
            job.actual_next_key = key;
            job.has_successor = false;
            job.shares_output = false;
            job.shares_non_interleaved_output = false;
        }
        frame.run_job(j);
        key = frame.job(j).actual_next_key;
    }
    key
}
