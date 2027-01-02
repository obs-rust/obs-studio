//! Tier 3: the original keyed-mutex hand-off of the GPU encode thread's
//! parallel jobs (`oracle_obs_gpu_encode_sync_*`, #6573) and the Rust entries
//! (#7707), over the same steps. A step starts a frame, marks a job done, or
//! starts a job's wait on its own thread. After each step the log records
//! which waits have returned. A wait the rule says returns (its predecessor
//! is done, or it is job 0) gets 5 s; one the rule says blocks gets 50 ms
//! when it starts and is looked at without waiting after later steps, so
//! a slow machine can only delay a return, never invent one. Both logs must
//! match each other and the rule. At the end every job of the frame is marked
//! done, which releases every wait, and the threads are joined.
//!
//! Excluded: a job index past the frame's jobs (the C reads and writes past
//! its array; the Rust ignores it) and a new frame while a wait blocks (the
//! GPU encode thread starts a frame only after the pool's run returned).
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use obs_core::ffi::gpu_encode_sync::{
    GpuEncodeSync, obs_gpu_encode_sync_begin, obs_gpu_encode_sync_create,
    obs_gpu_encode_sync_destroy, obs_gpu_encode_sync_done, obs_gpu_encode_sync_wait_predecessor,
};
use proptest::prelude::*;

/// `struct gpu_encode_sync` of the original, opaque.
#[repr(C)]
struct OracleSync {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn oracle_obs_gpu_encode_sync_create() -> *mut OracleSync;
    fn oracle_obs_gpu_encode_sync_begin(sync: *mut OracleSync, jobs: usize);
    fn oracle_obs_gpu_encode_sync_wait_predecessor(sync: *mut OracleSync, job_index: usize);
    fn oracle_obs_gpu_encode_sync_done(sync: *mut OracleSync, job_index: usize);
    fn oracle_obs_gpu_encode_sync_destroy(sync: *mut OracleSync);
}

/// The calls of one hand-off, callable from any thread.
#[derive(Clone, Copy)]
enum Handle {
    Original(*mut OracleSync),
    Ported(*mut GpuEncodeSync),
}
// SAFETY: both hand-offs are made for calls from the GPU encode thread and
// its workers at the same time; the handle outlives every thread (joined
// before destroy).
unsafe impl Send for Handle {}

impl Handle {
    fn begin(self, jobs: usize) {
        // SAFETY: a live hand-off (see `Send`).
        unsafe {
            match self {
                Self::Original(s) => oracle_obs_gpu_encode_sync_begin(s, jobs),
                Self::Ported(s) => obs_gpu_encode_sync_begin(s, jobs),
            }
        }
    }
    fn wait(self, index: usize) {
        // SAFETY: as above.
        unsafe {
            match self {
                Self::Original(s) => oracle_obs_gpu_encode_sync_wait_predecessor(s, index),
                Self::Ported(s) => obs_gpu_encode_sync_wait_predecessor(s, index),
            }
        }
    }
    fn done(self, index: usize) {
        // SAFETY: as above.
        unsafe {
            match self {
                Self::Original(s) => oracle_obs_gpu_encode_sync_done(s, index),
                Self::Ported(s) => obs_gpu_encode_sync_done(s, index),
            }
        }
    }
    fn destroy(self) {
        // SAFETY: the hand-off of `create()`, every thread joined.
        unsafe {
            match self {
                Self::Original(s) => oracle_obs_gpu_encode_sync_destroy(s),
                Self::Ported(s) => obs_gpu_encode_sync_destroy(s),
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// A new frame of this many jobs (only when no wait blocks).
    Begin(usize),
    /// Job `n % jobs` is done.
    Done(usize),
    /// Job `n % jobs` starts its wait.
    Wait(usize),
}

struct Waiter {
    index: usize,
    returned: Receiver<()>,
    thread: JoinHandle<()>,
    back: bool,
    /// Whether it was given its 50 ms once already.
    checked: bool,
}

fn trace(handle: Handle, steps: &[Step]) -> Vec<String> {
    let mut jobs = 0;
    let mut done: Vec<bool> = Vec::new();
    let mut waiters: Vec<Waiter> = Vec::new();
    let mut log = Vec::new();
    for &step in steps {
        match step {
            Step::Begin(n) => {
                if waiters.iter().any(|w| !w.back) {
                    continue;
                }
                handle.begin(n);
                jobs = n;
                done = vec![false; n];
                log.push(format!("begin {n}"));
            }
            Step::Done(n) if jobs > 0 => {
                let index = n % jobs;
                handle.done(index);
                done[index] = true;
                log.push(format!("done {index}"));
            }
            Step::Wait(n) if jobs > 0 => {
                let index = n % jobs;
                let (tx, rx) = mpsc::channel();
                let thread = thread::spawn(move || {
                    handle.wait(index);
                    let _ = tx.send(());
                });
                waiters.push(Waiter {
                    index,
                    returned: rx,
                    thread,
                    back: false,
                    checked: false,
                });
                log.push(format!("wait {index}"));
            }
            Step::Done(_) | Step::Wait(_) => continue,
        }
        let mut back = Vec::new();
        for (slot, waiter) in waiters.iter_mut().enumerate() {
            if !waiter.back {
                let rule = waiter.index == 0 || done[waiter.index - 1];
                let patience = if rule {
                    Duration::from_secs(5)
                } else if waiter.checked {
                    Duration::ZERO
                } else {
                    Duration::from_millis(50)
                };
                waiter.checked = true;
                waiter.back = waiter.returned.recv_timeout(patience).is_ok();
                assert_eq!(waiter.back, rule, "wait {} after {step:?}", waiter.index);
            }
            if waiter.back {
                back.push(slot);
            }
        }
        log.push(format!("back {back:?}"));
    }
    for index in 0..jobs {
        handle.done(index);
    }
    for waiter in waiters {
        waiter.thread.join().unwrap();
    }
    handle.destroy();
    log
}

fn compare(steps: &[Step]) {
    // SAFETY: `create()` has no precondition.
    let original = unsafe { oracle_obs_gpu_encode_sync_create() };
    assert!(!original.is_null());
    let ported = obs_gpu_encode_sync_create();
    let want = trace(Handle::Original(original), steps);
    let got = trace(Handle::Ported(ported), steps);
    assert_eq!(got, want, "steps {steps:?}");
}

#[test]
fn fixed_steps_match_the_original() {
    use Step::{Begin, Done, Wait};
    for steps in [
        vec![Begin(1), Wait(0), Done(0)],
        vec![Begin(3), Wait(2), Wait(1), Done(0), Done(1)],
        vec![Begin(3), Done(1), Wait(2), Wait(1), Done(0)],
        vec![Begin(4), Wait(3), Wait(3), Done(2), Begin(2), Wait(1)],
        vec![Begin(2), Done(0), Begin(2), Wait(1), Done(0)],
    ] {
        compare(&steps);
    }
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (1_usize..5).prop_map(Step::Begin),
        (0_usize..5).prop_map(Step::Done),
        (0_usize..5).prop_map(Step::Wait),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]
    #[test]
    fn random_steps_match_the_original(
        steps in proptest::collection::vec(step(), 1..8).prop_map(|mut s| {
            s.insert(0, Step::Begin(3));
            s
        })
    ) {
        compare(&steps);
    }
}
