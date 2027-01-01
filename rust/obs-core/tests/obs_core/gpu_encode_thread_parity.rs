//! Tier 3: the original thread of a mix's GPU encode loop
//! (`oracle_obs_gpu_encode_thread_*`: `pthread_create()` and
//! `pthread_join()` on a handle) and the Rust entries (#7707), over the same
//! bodies. A case starts a few threads at once, each on a body that records
//! its parameter and thread and then waits for its release; it joins them
//! on joiner threads in one order and releases them in another. The log
//! records which bodies ran, with which parameter and whether on a thread
//! of their own, and, after each release, which joins have returned. A join
//! the rule says returns gets 5 s; the joins the rule says block get 50 ms
//! together once they are all started, and are looked at without waiting
//! after each release, so a slow machine can only delay a return, never
//! invent one. Both logs must match each other and the rule.
//!
//! Excluded: a thread that cannot be started (the host decides; both
//! return NULL) and a body that panics (a C body cannot).
use core::ffi::c_void;
use std::ptr;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Condvar, Mutex};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::Duration;

use obs_core::ffi::gpu_encode_thread::{
    GpuEncodeThread, obs_gpu_encode_thread_join, obs_gpu_encode_thread_start,
};
use proptest::prelude::*;

/// `struct gpu_encode_thread_handle` of the original, opaque.
#[repr(C)]
struct OracleThread {
    _private: [u8; 0],
}

type ThreadFn = unsafe extern "C" fn(param: *mut c_void) -> *mut c_void;

unsafe extern "C" {
    fn oracle_obs_gpu_encode_thread_start(body: ThreadFn, param: *mut c_void) -> *mut OracleThread;
    fn oracle_obs_gpu_encode_thread_join(thread: *mut OracleThread);
}

/// One started thread of either side.
#[derive(Clone, Copy)]
enum Handle {
    Original(*mut OracleThread),
    Ported(*mut GpuEncodeThread),
}
// SAFETY: a handle is joined once, on the joiner thread it is sent to.
unsafe impl Send for Handle {}

impl Handle {
    fn join(self) {
        // SAFETY: a started thread, joined once.
        unsafe {
            match self {
                Self::Original(t) => oracle_obs_gpu_encode_thread_join(t),
                Self::Ported(t) => obs_gpu_encode_thread_join(t),
            }
        }
    }
}

#[derive(Default)]
struct State {
    /// The parameter and thread of each call.
    calls: Vec<(usize, ThreadId)>,
    released: bool,
}

/// What one body sees; lives until its thread is joined.
#[derive(Default)]
struct Body {
    state: Mutex<State>,
    wake: Condvar,
}

unsafe extern "C" fn body(param: *mut c_void) -> *mut c_void {
    // SAFETY: the case's `Body`, alive until the join.
    let body = unsafe { &*param.cast::<Body>() };
    let mut state = body.state.lock().unwrap();
    state.calls.push((param as usize, thread::current().id()));
    body.wake.notify_all();
    while !state.released {
        state = body.wake.wait(state).unwrap();
    }
    param
}

fn start(original: bool, body_of: &Body) -> Handle {
    let param = ptr::from_ref(body_of).cast_mut().cast::<c_void>();
    // SAFETY: `body` reads the `Body` behind `param`, which outlives the
    // join.
    unsafe {
        if original {
            let t = oracle_obs_gpu_encode_thread_start(body, param);
            assert!(!t.is_null());
            Handle::Original(t)
        } else {
            let t = obs_gpu_encode_thread_start(body, param);
            assert!(!t.is_null());
            Handle::Ported(t)
        }
    }
}

struct Joiner {
    returned: Receiver<()>,
    thread: JoinHandle<()>,
    back: bool,
}

/// Runs one case: `count` threads, joined in `joins` and released in
/// `releases` (both permutations of `0..count`).
fn trace(original: bool, count: usize, joins: &[usize], releases: &[usize]) -> Vec<String> {
    let here = thread::current().id();
    let bodies: Vec<Body> = (0..count).map(|_| Body::default()).collect();
    let handles: Vec<Handle> = bodies.iter().map(|b| start(original, b)).collect();
    let mut log = Vec::new();

    for (i, b) in bodies.iter().enumerate() {
        let mut state = b.state.lock().unwrap();
        while state.calls.is_empty() {
            let (next, timeout) = b.wake.wait_timeout(state, Duration::from_secs(5)).unwrap();
            state = next;
            assert!(
                !timeout.timed_out() || !state.calls.is_empty(),
                "body {i} never ran"
            );
        }
        let (param, id) = state.calls[0];
        let own = id != here;
        let right_param = param == ptr::from_ref(b) as usize;
        assert!(own && right_param, "body {i}");
        log.push(format!(
            "ran {i} calls {} own {own} param {right_param}",
            state.calls.len()
        ));
    }

    let mut joiners: Vec<Option<Joiner>> = (0..count).map(|_| None).collect();
    for &i in joins {
        let handle = handles[i];
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            handle.join();
            let _ = tx.send(());
        });
        joiners[i] = Some(Joiner {
            returned: rx,
            thread,
            back: false,
        });
    }
    thread::sleep(Duration::from_millis(50));
    for (i, joiner) in joiners.iter().enumerate() {
        let joiner = joiner.as_ref().unwrap();
        assert!(
            joiner.returned.try_recv().is_err(),
            "join {i} returned before its body"
        );
    }

    let mut released = vec![false; count];
    for &i in releases {
        {
            let mut state = bodies[i].state.lock().unwrap();
            state.released = true;
            bodies[i].wake.notify_all();
        }
        released[i] = true;
        let mut back = Vec::new();
        for (slot, joiner) in joiners.iter_mut().enumerate() {
            let joiner = joiner.as_mut().unwrap();
            if !joiner.back {
                let patience = if released[slot] {
                    Duration::from_secs(5)
                } else {
                    Duration::ZERO
                };
                joiner.back = joiner.returned.recv_timeout(patience).is_ok();
                assert_eq!(joiner.back, released[slot], "join {slot} after release {i}");
            }
            if joiner.back {
                back.push(slot);
            }
        }
        log.push(format!("release {i} back {back:?}"));
    }

    for joiner in joiners.into_iter().flatten() {
        joiner.thread.join().unwrap();
    }
    for (i, b) in bodies.iter().enumerate() {
        log.push(format!("calls {i} {}", b.state.lock().unwrap().calls.len()));
    }
    log
}

fn compare(count: usize, joins: &[usize], releases: &[usize]) {
    let want = trace(true, count, joins, releases);
    let got = trace(false, count, joins, releases);
    assert_eq!(got, want, "joins {joins:?} releases {releases:?}");
}

#[test]
fn fixed_cases_match_the_original() {
    compare(1, &[0], &[0]);
    compare(2, &[0, 1], &[1, 0]);
    compare(3, &[2, 0, 1], &[0, 2, 1]);
    compare(4, &[3, 2, 1, 0], &[0, 1, 2, 3]);
}

fn case() -> impl Strategy<Value = (usize, Vec<usize>, Vec<usize>)> {
    (1_usize..=4).prop_flat_map(|count| {
        let order = || Just((0..count).collect::<Vec<_>>()).prop_shuffle();
        (Just(count), order(), order())
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]
    #[test]
    fn random_cases_match_the_original((count, joins, releases) in case()) {
        compare(count, &joins, &releases);
    }
}
