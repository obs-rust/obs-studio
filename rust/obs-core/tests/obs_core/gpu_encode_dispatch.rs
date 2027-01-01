//! Tier 1: one frame's jobs of the GPU encode thread
//! (`obs_core::gpu_encode_dispatch`, #7707).
use std::ptr;

use obs_core::ffi::gpu_encode_dispatch::{Dispatch, obs_gpu_encode_dispatch};
use obs_core::gpu_encode_dispatch::{Frame, JobState, Plan, dispatch, next_key};

#[derive(Debug, PartialEq, Eq)]
enum Call {
    MarkShared,
    Ensure(usize),
    BeginSync(usize),
    Parallel(bool),
    Run(usize, u64, u64),
    SendOff(usize),
}

#[derive(Default)]
struct Fake {
    jobs: Vec<JobState>,
    calls: Vec<Call>,
    workers: bool,
    /// Keys the jobs hand on, by index (None: the expected one).
    hands_on: Vec<Option<u64>>,
    /// Jobs the pool sends off itself.
    pool_sends: Vec<bool>,
}

impl Fake {
    fn new(n: usize, workers: bool) -> Self {
        Self {
            jobs: vec![JobState::default(); n],
            workers,
            hands_on: vec![None; n],
            pool_sends: vec![true; n],
            ..Self::default()
        }
    }

    fn finish(&mut self, i: usize) {
        let job = &mut self.jobs[i];
        job.actual_next_key = self.hands_on[i].unwrap_or(job.expected_next_key);
    }
}

impl Frame for Fake {
    fn job(&mut self, index: usize) -> &mut JobState {
        &mut self.jobs[index]
    }
    fn mark_shared(&mut self) {
        self.calls.push(Call::MarkShared);
        for job in &mut self.jobs {
            job.shares_output = true;
        }
    }
    fn ensure_workers(&mut self, workers: usize) -> bool {
        self.calls.push(Call::Ensure(workers));
        self.workers
    }
    fn begin_sync(&mut self, jobs: usize) {
        self.calls.push(Call::BeginSync(jobs));
    }
    fn run_parallel(&mut self, sync_active: bool) {
        self.calls.push(Call::Parallel(sync_active));
        for i in 0..self.jobs.len() {
            self.finish(i);
            self.jobs[i].send_off_done = self.pool_sends[i];
        }
    }
    fn run_job(&mut self, index: usize) {
        let job = self.jobs[index];
        self.calls
            .push(Call::Run(index, job.lock_key, job.expected_next_key));
        self.finish(index);
    }
    fn send_off(&mut self, index: usize) {
        self.calls.push(Call::SendOff(index));
    }
}

fn plan(num_jobs: usize, lock_key: u64, shared_handle: bool, sync_ready: bool) -> Plan {
    Plan {
        num_jobs,
        num_encoders: num_jobs,
        lock_key,
        shared_handle,
        sync_ready,
    }
}

#[test]
fn the_last_encoder_hands_on_0_and_the_others_the_next_key() {
    assert_eq!(next_key(1, 3, 7), 8);
    assert_eq!(next_key(3, 3, 7), 0);
    assert_eq!(next_key(1, 1, 0), 1, "never the lock key itself");
    assert_eq!(next_key(1, 2, u64::MAX), 0, "wraps");
}

#[test]
fn a_frame_without_jobs_hands_on_its_own_key() {
    let mut fake = Fake::new(0, true);
    assert_eq!(dispatch(plan(0, 6, true, true), &mut fake), 6);
    assert!(fake.calls.is_empty());
}

#[test]
fn one_job_runs_alone_with_the_frame_key() {
    let mut fake = Fake::new(1, true);
    assert_eq!(dispatch(plan(1, 0, true, true), &mut fake), 1);
    assert_eq!(fake.calls, [Call::Run(0, 0, 1)]);
    assert!(!fake.jobs[0].has_successor);
    assert!(!fake.jobs[0].shares_output);
}

#[test]
fn several_jobs_chain_their_keys_and_run_on_the_pool() {
    let mut fake = Fake::new(3, true);
    assert_eq!(dispatch(plan(3, 4, true, true), &mut fake), 0);
    assert_eq!(
        fake.calls,
        [
            Call::MarkShared,
            Call::Ensure(2),
            Call::BeginSync(3),
            Call::Parallel(true)
        ]
    );
    let keys: Vec<_> = fake
        .jobs
        .iter()
        .map(|j| (j.lock_key, j.expected_next_key, j.has_successor))
        .collect();
    assert_eq!(keys, [(4, 5, true), (5, 6, true), (6, 0, false)]);
}

#[test]
fn a_texture_without_a_shared_handle_runs_on_the_pool_unsynced() {
    let mut fake = Fake::new(2, true);
    dispatch(plan(2, 0, false, false), &mut fake);
    assert_eq!(
        fake.calls,
        [Call::MarkShared, Call::Ensure(1), Call::Parallel(false)]
    );
}

#[test]
fn what_the_pool_left_unsent_is_sent_off_after_the_join_in_order() {
    let mut fake = Fake::new(3, true);
    fake.pool_sends = vec![false, true, false];
    fake.hands_on[2] = Some(42);
    assert_eq!(dispatch(plan(3, 0, true, true), &mut fake), 42);
    assert_eq!(fake.calls[4..], [Call::SendOff(0), Call::SendOff(2)]);
    assert!(fake.jobs.iter().all(|j| j.send_off_done));
}

#[test]
fn a_shared_handle_without_sync_runs_in_order_on_the_actual_keys() {
    let mut fake = Fake::new(3, true);
    fake.hands_on[0] = Some(10);
    assert_eq!(dispatch(plan(3, 2, true, false), &mut fake), 0);
    assert_eq!(
        fake.calls,
        [
            Call::MarkShared,
            Call::Run(0, 2, 3),
            Call::Run(1, 10, 11),
            Call::Run(2, 11, 0)
        ]
    );
    assert!(
        fake.jobs
            .iter()
            .all(|j| !j.has_successor && !j.shares_output)
    );
}

#[test]
fn no_workers_runs_in_order() {
    let mut fake = Fake::new(2, false);
    dispatch(plan(2, 0, true, true), &mut fake);
    assert_eq!(
        fake.calls,
        [
            Call::MarkShared,
            Call::Ensure(1),
            Call::Run(0, 0, 1),
            Call::Run(1, 1, 0)
        ]
    );
}

#[test]
fn skipped_encoders_keep_the_last_key_from_0() {
    let mut fake = Fake::new(2, true);
    let mut p = plan(2, 0, false, false);
    p.num_encoders = 3;
    assert_eq!(dispatch(p, &mut fake), 2);
}

#[test]
fn the_c_entry_takes_null() {
    // SAFETY: NULL is allowed.
    assert_eq!(unsafe { obs_gpu_encode_dispatch(ptr::null()) }, 0);
    let d = Dispatch {
        param: ptr::null_mut(),
        num_jobs: 2,
        num_encoders: 2,
        lock_key: 3,
        shared_handle: false,
        pool: ptr::null_mut(),
        sync: ptr::null_mut(),
        job: None,
        mark_shared: None,
        run_job: None,
        send_off: None,
    };
    // SAFETY: a valid dispatch without callbacks.
    assert_eq!(unsafe { obs_gpu_encode_dispatch(&raw const d) }, 3);
}
