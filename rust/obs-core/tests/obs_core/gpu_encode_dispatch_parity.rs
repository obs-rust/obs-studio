//! Tier 3: the original job dispatch of one frame of the GPU encode thread
//! (`oracle_obs_gpu_encode_dispatch`) and the Rust entry (#7707), over the
//! same frames: fixed cases and proptest frames of up to 5 jobs of up to 6
//! encoders, with any frame key (0, near `u64::MAX` too), shared handle,
//! with or without a sync and a pool (a real one of the thread's, or none),
//! keys the encoders hand on and send-offs the pooled jobs leave. Both must
//! make the same calls in the same order (the pooled runs, which happen at
//! once, as a set), show each job the same state and sync when it runs,
//! leave every job the same and hand on the same key.
use std::ffi::c_void;
use std::ptr;
use std::sync::Mutex;

use obs_core::ffi::gpu_encode_dispatch::{Dispatch, obs_gpu_encode_dispatch};
use obs_core::ffi::gpu_encode_pool::{
    GpuEncodePool, obs_gpu_encode_pool_create, obs_gpu_encode_pool_destroy,
};
use obs_core::ffi::gpu_encode_sync::{
    GpuEncodeSync, obs_gpu_encode_sync_create, obs_gpu_encode_sync_destroy,
};
use obs_core::gpu_encode_dispatch::JobState;
use proptest::prelude::*;

unsafe extern "C" {
    /// Takes a `*const Dispatch`, untyped here: the pool and sync it names
    /// are opaque to C.
    fn oracle_obs_gpu_encode_dispatch(dispatch: *const c_void) -> u64;
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Call {
    MarkShared,
    /// Index, state seen, with a sync, pooled.
    RunJob(usize, JobStateKey, bool, bool),
    SendOff(usize),
}

/// The fields of a `JobState`, orderable.
type JobStateKey = (u64, u64, u64, bool, bool, bool, bool, bool, bool);

fn key_of(j: &JobState) -> JobStateKey {
    (
        j.lock_key,
        j.expected_next_key,
        j.actual_next_key,
        j.received,
        j.success,
        j.send_off_done,
        j.shares_output,
        j.shares_non_interleaved_output,
        j.has_successor,
    )
}

/// What a job's encoder does: the key it hands on (None: the expected
/// one), its outcome, and whether a pooled run sends its packet off.
#[derive(Clone, Copy, Debug)]
struct Encoder {
    hands_on: Option<u64>,
    success: bool,
    received: bool,
    pool_sends: bool,
    shares: bool,
}

#[derive(Clone, Debug)]
struct Case {
    encoders: Vec<Encoder>,
    num_encoders: usize,
    lock_key: u64,
    shared_handle: bool,
    sync: bool,
    pool: bool,
}

struct Recorder {
    encoders: Vec<Encoder>,
    /// The jobs' states, `encoders.len()` of them. The dispatch writes them
    /// through `job()` on its thread; each pooled run writes only its own.
    jobs: *mut JobState,
    /// Calls in order, the pooled runs apart.
    calls: Mutex<Vec<Call>>,
    pooled: Mutex<Vec<Call>>,
}

fn rec<'a>(param: *mut c_void) -> &'a Recorder {
    // SAFETY: every callback gets the recorder `run` passes as param, alive
    // for the whole dispatch.
    unsafe { &*param.cast::<Recorder>() }
}

fn job_at(r: &Recorder, index: usize) -> *mut JobState {
    assert!(index < r.encoders.len());
    // SAFETY: in bounds of the `encoders.len()` states.
    unsafe { r.jobs.add(index) }
}

unsafe extern "C" fn cb_job(param: *mut c_void, index: usize) -> *mut JobState {
    job_at(rec(param), index)
}

unsafe extern "C" fn cb_mark_shared(param: *mut c_void) {
    let r = rec(param);
    r.calls.lock().unwrap().push(Call::MarkShared);
    for (index, enc) in r.encoders.iter().enumerate() {
        // SAFETY: on the dispatching thread, no pooled run going.
        let job = unsafe { &mut *job_at(r, index) };
        job.shares_output = enc.shares;
        job.shares_non_interleaved_output = enc.shares && !enc.received;
    }
}

unsafe extern "C" fn cb_run_job(
    param: *mut c_void,
    index: usize,
    sync: *mut GpuEncodeSync,
    pooled: bool,
) {
    let r = rec(param);
    let enc = r.encoders[index];
    // SAFETY: nothing else touches job `index` during its run.
    let job = unsafe { &mut *job_at(r, index) };
    let call = Call::RunJob(index, key_of(job), !sync.is_null(), pooled);
    if pooled {
        r.pooled.lock().unwrap().push(call);
    } else {
        r.calls.lock().unwrap().push(call);
    }
    job.actual_next_key = enc.hands_on.unwrap_or(job.expected_next_key);
    job.success = enc.success;
    job.received = enc.received;
    if pooled && enc.pool_sends {
        job.send_off_done = true;
    }
}

unsafe extern "C" fn cb_send_off(param: *mut c_void, index: usize) {
    let r = rec(param);
    r.calls.lock().unwrap().push(Call::SendOff(index));
}

type Outcome = (u64, Vec<Call>, Vec<Call>, Vec<JobStateKey>);

fn run(case: &Case, entry: unsafe extern "C" fn(*const Dispatch) -> u64) -> Outcome {
    let n = case.encoders.len();
    let mut jobs = vec![JobState::default(); n];
    let mut r = Recorder {
        encoders: case.encoders.clone(),
        jobs: jobs.as_mut_ptr(),
        calls: Mutex::new(Vec::new()),
        pooled: Mutex::new(Vec::new()),
    };
    let pool: *mut GpuEncodePool = if case.pool {
        obs_gpu_encode_pool_create()
    } else {
        ptr::null_mut()
    };
    let sync: *mut GpuEncodeSync = if case.sync {
        obs_gpu_encode_sync_create()
    } else {
        ptr::null_mut()
    };
    let d = Dispatch {
        param: (&raw mut r).cast(),
        num_jobs: n,
        num_encoders: case.num_encoders,
        lock_key: case.lock_key,
        shared_handle: case.shared_handle,
        pool,
        sync,
        job: Some(cb_job),
        mark_shared: Some(cb_mark_shared),
        run_job: Some(cb_run_job),
        send_off: Some(cb_send_off),
    };
    // SAFETY: `d`, the recorder, its states, the pool and the sync live
    // through the call.
    let key = unsafe { entry(ptr::from_ref(&d)) };
    // SAFETY: made above (or NULL), used by nothing else now.
    unsafe {
        obs_gpu_encode_pool_destroy(pool);
        obs_gpu_encode_sync_destroy(sync);
    }
    let mut pooled = r.pooled.into_inner().unwrap();
    pooled.sort();
    let calls = r.calls.into_inner().unwrap();
    (key, calls, pooled, jobs.iter().map(key_of).collect())
}

unsafe extern "C" fn original(dispatch: *const Dispatch) -> u64 {
    // SAFETY: the same struct, as the C declares it.
    unsafe { oracle_obs_gpu_encode_dispatch(dispatch.cast()) }
}

fn check(case: &Case) {
    let original = run(case, original);
    let ported = run(case, obs_gpu_encode_dispatch);
    assert_eq!(original, ported, "case {case:?}");
}

const PLAIN: Encoder = Encoder {
    hands_on: None,
    success: true,
    received: true,
    pool_sends: true,
    shares: false,
};

fn case(n: usize, lock_key: u64, shared_handle: bool, sync: bool, pool: bool) -> Case {
    Case {
        encoders: vec![PLAIN; n],
        num_encoders: n,
        lock_key,
        shared_handle,
        sync,
        pool,
    }
}

#[test]
fn fixed_cases_match_the_original() {
    for n in 0..4 {
        for key in [0, 5, u64::MAX] {
            for (handle, sync, pool) in [
                (true, true, true),
                (true, false, true),
                (false, false, true),
                (false, true, false),
                (true, true, false),
            ] {
                check(&case(n, key, handle, sync, pool));
            }
        }
    }
    let mut deferred = case(3, 0, true, true, true);
    deferred.encoders[1].pool_sends = false;
    deferred.encoders[2].hands_on = Some(9);
    check(&deferred);
    let mut fallback = case(3, 4, true, false, true);
    fallback.encoders[0].hands_on = Some(4);
    fallback.encoders[1].shares = true;
    fallback.num_encoders = 5;
    check(&fallback);
}

fn any_encoder() -> impl Strategy<Value = Encoder> {
    (
        prop::option::of(prop_oneof![Just(0u64), Just(u64::MAX), any::<u64>()]),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(hands_on, success, received, pool_sends, shares)| Encoder {
                hands_on,
                success,
                received,
                pool_sends,
                shares,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn any_frame_matches_the_original(
        encoders in prop::collection::vec(any_encoder(), 0..5),
        extra in 0usize..2,
        lock_key in prop_oneof![Just(0u64), Just(u64::MAX - 1), any::<u64>()],
        shared_handle in any::<bool>(),
        sync in any::<bool>(),
        pool in any::<bool>(),
    ) {
        let num_encoders = encoders.len() + extra;
        check(&Case { encoders, num_encoders, lock_key, shared_handle, sync, pool });
    }
}
