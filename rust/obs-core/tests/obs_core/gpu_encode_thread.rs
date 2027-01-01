//! Tier 1 for `obs-core::gpu_encode_thread` and its hidden entries (#7707):
//! the thread of a mix's GPU encode loop.
use core::ffi::c_void;
use std::hint::black_box;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use obs_core::ffi::gpu_encode_thread::{obs_gpu_encode_thread_join, obs_gpu_encode_thread_start};
use obs_core::gpu_encode_thread::{EncodeThread, THREAD_NAME};

const BLOCKS: Duration = Duration::from_millis(100);
const RETURNS: Duration = Duration::from_secs(5);

#[test]
fn the_body_runs_once_on_its_own_named_thread() {
    let here = thread::current().id();
    let (tx, rx) = mpsc::channel();
    let thread = EncodeThread::start(move || {
        let current = thread::current();
        tx.send((current.id(), current.name().map(str::to_owned)))
            .unwrap();
    })
    .unwrap();
    let (id, name) = rx.recv_timeout(RETURNS).unwrap();
    assert_ne!(id, here);
    assert_eq!(name.as_deref(), Some(THREAD_NAME));
    thread.join();
    assert!(rx.recv_timeout(Duration::ZERO).is_err());
}

#[test]
fn join_returns_once_the_body_has() {
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let done = Arc::new(AtomicUsize::new(0));
    let body_done = Arc::clone(&done);
    let thread = EncodeThread::start(move || {
        release_rx.recv().unwrap();
        body_done.store(1, Ordering::Relaxed);
    })
    .unwrap();
    thread::sleep(BLOCKS);
    assert!(!thread.is_finished());

    let (joined_tx, joined_rx) = mpsc::channel();
    let joiner = thread::spawn(move || {
        thread.join();
        joined_tx.send(()).unwrap();
    });
    assert!(joined_rx.recv_timeout(BLOCKS).is_err());
    release_tx.send(()).unwrap();
    joined_rx.recv_timeout(RETURNS).unwrap();
    joiner.join().unwrap();
    assert_eq!(done.load(Ordering::Relaxed), 1);
}

#[test]
fn the_thread_has_more_stack_than_rusts_default() {
    let (tx, rx) = mpsc::channel();
    let thread = EncodeThread::start(move || {
        // 3 MiB on the stack, more than std's 2 MiB default, used in place.
        let mut frame = [1_u8; 3 * 1024 * 1024];
        black_box(&mut frame);
        tx.send(frame.iter().map(|&b| usize::from(b)).sum::<usize>())
            .unwrap();
    })
    .unwrap();
    assert_eq!(rx.recv_timeout(RETURNS).unwrap(), 3 * 1024 * 1024);
    thread.join();
}

#[test]
fn a_panicking_body_still_joins() {
    let (tx, rx) = mpsc::channel::<()>();
    let thread = EncodeThread::start(move || {
        let _tx = tx;
        panic!("a Rust body may panic");
    })
    .unwrap();
    assert!(rx.recv_timeout(RETURNS).is_err());
    thread.join();
}

struct Seen {
    calls: AtomicUsize,
    param: Mutex<usize>,
    thread: Mutex<Option<thread::ThreadId>>,
}

unsafe extern "C" fn record(param: *mut c_void) -> *mut c_void {
    // SAFETY: the test's `Seen`, alive until the join.
    let seen = unsafe { &*param.cast::<Seen>() };
    *seen.param.lock().unwrap() = param as usize;
    *seen.thread.lock().unwrap() = Some(thread::current().id());
    seen.calls.fetch_add(1, Ordering::Relaxed);
    param
}

#[test]
fn the_entries_run_the_c_body_with_its_param() {
    let seen = Seen {
        calls: AtomicUsize::new(0),
        param: Mutex::new(0),
        thread: Mutex::new(None),
    };
    let param = ptr::from_ref(&seen).cast_mut().cast::<c_void>();
    // SAFETY: `record` reads the `Seen` behind `param`, which outlives the
    // join.
    let thread = unsafe { obs_gpu_encode_thread_start(record, param) };
    assert!(!thread.is_null());
    // SAFETY: a started thread, joined once.
    unsafe { obs_gpu_encode_thread_join(thread) };
    assert_eq!(seen.calls.load(Ordering::Relaxed), 1);
    assert_eq!(*seen.param.lock().unwrap(), param as usize);
    let ran_on = seen.thread.lock().unwrap().unwrap();
    assert_ne!(ran_on, thread::current().id());
}

#[test]
fn null_joins_nothing() {
    // SAFETY: NULL is allowed.
    unsafe { obs_gpu_encode_thread_join(ptr::null_mut()) };
}
