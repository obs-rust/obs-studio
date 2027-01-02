//! Tier 1 for `obs-core::gpu_encode_pool` and its hidden entries (#7707):
//! the worker threads of a mix's GPU encode thread.
use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread::{self, ThreadId};
use std::time::Duration;

use obs_core::ffi::gpu_encode_pool::{
    obs_gpu_encode_pool_create, obs_gpu_encode_pool_destroy, obs_gpu_encode_pool_ensure,
    obs_gpu_encode_pool_run,
};
use obs_core::gpu_encode_pool::{Job, Pool, THREAD_NAME};

fn no_start() {}

/// Which thread ran each index of one run.
fn record(calls: &Arc<Mutex<Vec<(usize, ThreadId)>>>) -> Job {
    let calls = Arc::clone(calls);
    Arc::new(move |index| {
        calls.lock().unwrap().push((index, thread::current().id()));
    })
}

#[test]
fn a_run_calls_every_index_once_and_the_first_on_the_caller() {
    let mut pool = Pool::new(no_start);
    assert!(pool.ensure(3));
    assert_eq!(pool.workers(), 3);
    let calls = Arc::new(Mutex::new(Vec::new()));
    assert!(pool.run(4, &record(&calls)));

    let calls = calls.lock().unwrap().clone();
    let indexes: Vec<usize> = {
        let mut v: Vec<usize> = calls.iter().map(|c| c.0).collect();
        v.sort_unstable();
        v
    };
    assert_eq!(indexes, [0, 1, 2, 3]);
    let me = thread::current().id();
    let threads: BTreeSet<_> = calls.iter().map(|c| format!("{:?}", c.1)).collect();
    assert_eq!(threads.len(), 4, "each index on its own thread");
    for (index, id) in calls {
        assert_eq!(index == 0, id == me, "index {index}");
    }
}

#[test]
fn the_jobs_of_a_run_run_at_the_same_time() {
    let mut pool = Pool::new(no_start);
    assert!(pool.ensure(3));
    // Every job waits for all four: a pool that ran them one after the
    // other would never get past the barrier.
    let barrier = Arc::new(Barrier::new(4));
    let passed = Arc::new(AtomicUsize::new(0));
    let job: Job = {
        let barrier = Arc::clone(&barrier);
        let passed = Arc::clone(&passed);
        Arc::new(move |_| {
            barrier.wait();
            passed.fetch_add(1, Ordering::SeqCst);
        })
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let runner = thread::spawn(move || {
        assert!(pool.run(4, &job));
        tx.send(()).unwrap();
        pool
    });
    rx.recv_timeout(Duration::from_secs(10))
        .expect("the four jobs met");
    drop(runner.join().unwrap());
    assert_eq!(passed.load(Ordering::SeqCst), 4);
}

#[test]
fn a_run_returns_only_after_every_job_returned() {
    let mut pool = Pool::new(no_start);
    assert!(pool.ensure(2));
    let finished = Arc::new(AtomicUsize::new(0));
    let job: Job = {
        let finished = Arc::clone(&finished);
        Arc::new(move |index| {
            if index != 0 {
                thread::sleep(Duration::from_millis(50));
            }
            finished.fetch_add(1, Ordering::SeqCst);
        })
    };
    assert!(pool.run(3, &job));
    assert_eq!(finished.load(Ordering::SeqCst), 3);
}

#[test]
fn a_worker_keeps_its_thread_for_the_next_run() {
    let mut pool = Pool::new(no_start);
    assert!(pool.ensure(2));
    let first = Arc::new(Mutex::new(Vec::new()));
    let second = Arc::new(Mutex::new(Vec::new()));
    assert!(pool.run(3, &record(&first)));
    assert!(pool.run(3, &record(&second)));
    let mut first = first.lock().unwrap().clone();
    let mut second = second.lock().unwrap().clone();
    first.sort_by_key(|c| c.0);
    second.sort_by_key(|c| c.0);
    assert_eq!(first, second, "index i runs on the same thread each time");
}

#[test]
fn a_run_with_fewer_jobs_uses_the_first_workers() {
    let mut pool = Pool::new(no_start);
    assert!(pool.ensure(3));
    let all = Arc::new(Mutex::new(Vec::new()));
    assert!(pool.run(4, &record(&all)));
    let some = Arc::new(Mutex::new(Vec::new()));
    assert!(pool.run(2, &record(&some)));
    let all = all.lock().unwrap().clone();
    let some = some.lock().unwrap().clone();
    assert_eq!(some.len(), 2);
    for (index, id) in some {
        assert!(all.contains(&(index, id)), "index {index} on its worker");
    }
}

#[test]
fn ensure_only_grows_the_pool() {
    let mut pool = Pool::new(no_start);
    assert_eq!(pool.workers(), 0);
    assert!(pool.ensure(0));
    assert_eq!(pool.workers(), 0);
    assert!(pool.ensure(2));
    assert_eq!(pool.workers(), 2);
    assert!(pool.ensure(1));
    assert_eq!(pool.workers(), 2);
    assert!(pool.ensure(5));
    assert_eq!(pool.workers(), 5);
}

#[test]
fn one_job_runs_on_the_caller_without_workers() {
    let mut pool = Pool::new(no_start);
    let calls = Arc::new(Mutex::new(Vec::new()));
    assert!(pool.run(1, &record(&calls)));
    assert_eq!(calls.lock().unwrap().clone(), [(0, thread::current().id())]);
    let none = Arc::new(Mutex::new(Vec::new()));
    assert!(pool.run(0, &record(&none)));
    assert!(none.lock().unwrap().is_empty());
}

#[test]
fn more_jobs_than_workers_run_none() {
    let mut pool = Pool::new(no_start);
    assert!(pool.ensure(1));
    let calls = Arc::new(Mutex::new(Vec::new()));
    assert!(!pool.run(3, &record(&calls)));
    assert!(calls.lock().unwrap().is_empty());
}

static STARTED: AtomicUsize = AtomicUsize::new(0);
static EXITED: AtomicUsize = AtomicUsize::new(0);

struct ExitCount;
impl Drop for ExitCount {
    fn drop(&mut self) {
        EXITED.fetch_add(1, Ordering::SeqCst);
    }
}
thread_local! {
    static EXIT: Cell<Option<ExitCount>> = const { Cell::new(None) };
}

fn count_start() {
    STARTED.fetch_add(1, Ordering::SeqCst);
    EXIT.with(|e| e.set(Some(ExitCount)));
}

#[test]
fn each_worker_starts_once_and_dropping_the_pool_joins_them() {
    let mut pool = Pool::new(count_start);
    assert!(pool.ensure(3));
    let calls = Arc::new(Mutex::new(Vec::new()));
    assert!(pool.run(4, &record(&calls)));
    assert!(pool.run(4, &record(&calls)));
    drop(pool);
    // Only this test uses count_start.
    assert_eq!(STARTED.load(Ordering::SeqCst), 3);
    assert_eq!(EXITED.load(Ordering::SeqCst), 3, "every worker has exited");
}

/// Uses 4 MiB of stack, more than the 2 MiB default of a Rust thread. Its own
/// frame, so the caller's job 0 does not reserve it.
#[inline(never)]
fn deep_stack() -> u64 {
    let big = [1_u8; 4 * 1024 * 1024];
    std::hint::black_box(&big)
        .iter()
        .map(|&b| u64::from(b))
        .sum()
}

#[test]
fn a_worker_thread_has_the_c_name_and_the_c_stack() {
    let mut pool = Pool::new(no_start);
    assert!(pool.ensure(1));
    let seen = Arc::new(Mutex::new(None));
    let job: Job = {
        let seen = Arc::clone(&seen);
        Arc::new(move |index| {
            if index == 1 {
                let sum = deep_stack();
                *seen.lock().unwrap() = Some((thread::current().name().map(str::to_owned), sum));
            }
        })
    };
    assert!(pool.run(2, &job));
    let (name, sum) = seen.lock().unwrap().clone().unwrap();
    assert_eq!(name.as_deref(), Some(THREAD_NAME));
    assert_eq!(sum, 4 * 1024 * 1024);
}

#[test]
fn a_gone_worker_does_not_hang_the_run() {
    let mut pool = Pool::new(no_start);
    assert!(pool.ensure(2));
    let calls = Arc::new(AtomicUsize::new(0));
    let panicking: Job = {
        let calls = Arc::clone(&calls);
        Arc::new(move |index| {
            calls.fetch_add(1, Ordering::SeqCst);
            assert_ne!(index, 2, "worker 1 ends here");
        })
    };
    assert!(pool.run(3, &panicking));
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    // Worker 1's thread is gone: its next job runs on the caller.
    let again = Arc::new(Mutex::new(Vec::new()));
    assert!(pool.run(3, &record(&again)));
    let again = again.lock().unwrap().clone();
    let me = thread::current().id();
    assert_eq!(again.len(), 3);
    assert!(again.contains(&(0, me)));
    assert!(again.contains(&(2, me)));
}

// The hidden C entries, with a C-shaped job.

struct CRun {
    calls: Mutex<Vec<(usize, ThreadId)>>,
}

unsafe extern "C" fn c_job(param: *mut c_void, index: usize) {
    // SAFETY: `param` is the `CRun` of the running test.
    let run = unsafe { &*param.cast::<CRun>() };
    run.calls
        .lock()
        .unwrap()
        .push((index, thread::current().id()));
}

#[test]
fn the_c_entries_run_a_c_job_on_its_workers() {
    let pool = obs_gpu_encode_pool_create();
    assert!(!pool.is_null());
    // SAFETY: a live pool, this thread only.
    unsafe {
        assert!(obs_gpu_encode_pool_ensure(pool, 2));
        let mut run = CRun {
            calls: Mutex::new(Vec::new()),
        };
        obs_gpu_encode_pool_run(pool, 3, Some(c_job), (&raw mut run).cast());
        let mut calls = run.calls.into_inner().unwrap();
        calls.sort_by_key(|c| c.0);
        assert_eq!(calls.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(calls[0].1, thread::current().id());
        assert_ne!(calls[1].1, calls[2].1);
        assert_ne!(calls[1].1, calls[0].1);
        obs_gpu_encode_pool_destroy(pool);
    }
}

#[test]
fn the_c_entries_take_null() {
    // SAFETY: NULL is refused or ignored by every entry.
    unsafe {
        assert!(!obs_gpu_encode_pool_ensure(std::ptr::null_mut(), 1));
        obs_gpu_encode_pool_run(std::ptr::null_mut(), 1, Some(c_job), std::ptr::null_mut());
        obs_gpu_encode_pool_destroy(std::ptr::null_mut());
        let pool = obs_gpu_encode_pool_create();
        obs_gpu_encode_pool_run(pool, 1, None, std::ptr::null_mut());
        obs_gpu_encode_pool_destroy(pool);
    }
}
