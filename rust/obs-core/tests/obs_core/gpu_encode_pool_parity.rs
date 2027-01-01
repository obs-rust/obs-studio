//! Tier 3: the original worker pool of the GPU encode thread
//! (`oracle_obs_gpu_encode_pool_*`, #6573) and the Rust entries (#7707), over
//! the same C job and the same steps (ensure, run). Each run is logged as the
//! thread that ran each index, named by order of first appearance (0 is the
//! caller), so both logs match when both pools run index 0 on the caller,
//! index i on worker i - 1, keep each worker's thread for later runs and run
//! every index of a run once. A run waits on a barrier of all its jobs, so a
//! pool that ran them one after the other fails the run (timeout). Both pools
//! are destroyed at the end, which joins their workers.
//!
//! Excluded: a run with more jobs than workers + 1 (the C reads past its
//! worker array; the Rust runs none) and a job that never returns.
use core::ffi::c_void;
use std::sync::{Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use obs_core::ffi::gpu_encode_pool::{
    GpuEncodePool, obs_gpu_encode_pool_create, obs_gpu_encode_pool_destroy,
    obs_gpu_encode_pool_ensure, obs_gpu_encode_pool_run,
};
use proptest::prelude::*;

/// `struct gpu_encode_pool` of the original, opaque.
#[repr(C)]
struct OraclePool {
    _private: [u8; 0],
}

type JobFn = unsafe extern "C" fn(*mut c_void, usize);

unsafe extern "C" {
    fn oracle_obs_gpu_encode_pool_create() -> *mut OraclePool;
    fn oracle_obs_gpu_encode_pool_ensure(pool: *mut OraclePool, needed: usize) -> bool;
    fn oracle_obs_gpu_encode_pool_run(
        pool: *mut OraclePool,
        count: usize,
        job: JobFn,
        param: *mut c_void,
    );
    fn oracle_obs_gpu_encode_pool_destroy(pool: *mut OraclePool);
}

/// One run's state, shared by its jobs.
struct Run {
    count: usize,
    calls: Mutex<Vec<(usize, ThreadId)>>,
    arrived: Mutex<usize>,
    all: Condvar,
    met: Mutex<bool>,
}

unsafe extern "C" fn job(param: *mut c_void, index: usize) {
    // SAFETY: `param` is the `Run` of the running step.
    let run = unsafe { &*param.cast::<Run>() };
    run.calls
        .lock()
        .unwrap()
        .push((index, thread::current().id()));
    // Wait until every job of the run has started, for at most 5 s.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut arrived = run.arrived.lock().unwrap();
    *arrived += 1;
    run.all.notify_all();
    while *arrived < run.count {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        arrived = run.all.wait_timeout(arrived, left).unwrap().0;
    }
    *run.met.lock().unwrap() = true;
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Ensure(usize),
    Run(usize),
}

trait Pool {
    fn ensure(&mut self, needed: usize) -> bool;
    fn run(&mut self, count: usize, run: &mut Run);
}

struct Original(*mut OraclePool);
impl Pool for Original {
    fn ensure(&mut self, needed: usize) -> bool {
        // SAFETY: a live pool, this thread only.
        unsafe { oracle_obs_gpu_encode_pool_ensure(self.0, needed) }
    }
    fn run(&mut self, count: usize, run: &mut Run) {
        // SAFETY: as above; `run` outlives the call.
        unsafe { oracle_obs_gpu_encode_pool_run(self.0, count, job, (&raw mut *run).cast()) }
    }
}
impl Drop for Original {
    fn drop(&mut self) {
        // SAFETY: the pool of `create()`, no call running.
        unsafe { oracle_obs_gpu_encode_pool_destroy(self.0) }
    }
}

struct Ported(*mut GpuEncodePool);
impl Pool for Ported {
    fn ensure(&mut self, needed: usize) -> bool {
        // SAFETY: a live pool, this thread only.
        unsafe { obs_gpu_encode_pool_ensure(self.0, needed) }
    }
    fn run(&mut self, count: usize, run: &mut Run) {
        // SAFETY: as above; `run` outlives the call.
        unsafe { obs_gpu_encode_pool_run(self.0, count, Some(job), (&raw mut *run).cast()) }
    }
}
impl Drop for Ported {
    fn drop(&mut self) {
        // SAFETY: the pool of `create()`, no call running.
        unsafe { obs_gpu_encode_pool_destroy(self.0) }
    }
}

/// What a pool did for `steps`: each ensure's answer, and for each run the
/// thread of each index (by order of first appearance, the caller is 0) and
/// whether all its jobs met.
fn trace(pool: &mut dyn Pool, steps: &[Step]) -> Vec<String> {
    let mut threads = vec![thread::current().id()];
    let mut workers = 0;
    let mut log = Vec::new();
    for &step in steps {
        match step {
            Step::Ensure(needed) => {
                let ok = pool.ensure(needed);
                if ok {
                    workers = workers.max(needed);
                }
                log.push(format!("ensure {needed} {ok}"));
            }
            Step::Run(count) if count <= workers + 1 => {
                let mut run = Run {
                    count,
                    calls: Mutex::new(Vec::new()),
                    arrived: Mutex::new(0),
                    all: Condvar::new(),
                    met: Mutex::new(count == 0),
                };
                pool.run(count, &mut run);
                let mut calls = run.calls.into_inner().unwrap();
                calls.sort_by_key(|c| c.0);
                let named: Vec<(usize, usize)> = calls
                    .into_iter()
                    .map(|(index, id)| {
                        let slot = threads.iter().position(|&t| t == id).unwrap_or_else(|| {
                            threads.push(id);
                            threads.len() - 1
                        });
                        (index, slot)
                    })
                    .collect();
                let met = *run.met.lock().unwrap() || count <= 1;
                log.push(format!("run {count} {named:?} met={met}"));
            }
            Step::Run(_) => {}
        }
    }
    log
}

fn compare(steps: &[Step]) {
    // SAFETY: `create()` has no precondition.
    let mut original = Original(unsafe { oracle_obs_gpu_encode_pool_create() });
    let mut ported = Ported(obs_gpu_encode_pool_create());
    let want = trace(&mut original, steps);
    let got = trace(&mut ported, steps);
    assert_eq!(got, want, "steps {steps:?}");
    drop(original);
    drop(ported);
}

#[test]
fn fixed_steps_match_the_original() {
    use Step::{Ensure, Run};
    for steps in [
        vec![Run(1), Run(0)],
        vec![Ensure(0), Run(1)],
        vec![Ensure(3), Run(4), Run(4)],
        vec![Ensure(1), Run(2), Ensure(3), Run(4), Run(2), Run(3)],
        vec![Ensure(2), Ensure(1), Run(3), Run(1), Run(3)],
        vec![Ensure(4), Run(5), Ensure(6), Run(7), Run(5)],
    ] {
        compare(&steps);
    }
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0_usize..6).prop_map(Step::Ensure),
        (0_usize..7).prop_map(Step::Run)
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]
    #[test]
    fn random_steps_match_the_original(steps in proptest::collection::vec(step(), 1..8)) {
        compare(&steps);
    }
}
