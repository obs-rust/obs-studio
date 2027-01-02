//! Tier 1 for `obs-core::gpu_encode_sync` and its hidden entries (#7707):
//! the keyed-mutex hand-off of a mix's GPU encode thread's parallel jobs.
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use obs_core::ffi::gpu_encode_sync::{
    obs_gpu_encode_sync_begin, obs_gpu_encode_sync_create, obs_gpu_encode_sync_destroy,
    obs_gpu_encode_sync_done, obs_gpu_encode_sync_wait_predecessor,
};
use obs_core::gpu_encode_sync::FrameSync;

const BLOCKS: Duration = Duration::from_millis(100);
const RETURNS: Duration = Duration::from_secs(5);

/// Starts `wait_predecessor(index)` on its own thread; the receiver gets a
/// message when it returns.
fn wait_on_thread(
    sync: &Arc<FrameSync>,
    index: usize,
) -> (mpsc::Receiver<()>, thread::JoinHandle<()>) {
    let sync = Arc::clone(sync);
    let (tx, rx) = mpsc::channel();
    let thread = thread::spawn(move || {
        sync.wait_predecessor(index);
        tx.send(()).unwrap();
    });
    (rx, thread)
}

fn until(what: impl Fn() -> bool) {
    let deadline = Instant::now() + RETURNS;
    while !what() {
        assert!(Instant::now() < deadline, "timed out");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_first_job_never_waits() {
    let sync = FrameSync::new();
    sync.begin(3);
    sync.wait_predecessor(0);
    assert_eq!(sync.waiters(), 0);
}

#[test]
fn a_job_waits_until_the_job_before_it_is_done() {
    let sync = Arc::new(FrameSync::new());
    sync.begin(3);
    let (returned, thread) = wait_on_thread(&sync, 2);
    until(|| sync.waiters() == 1);
    // Job 0 is done, job 1 is not: job 2 still waits.
    sync.done(0);
    assert!(returned.recv_timeout(BLOCKS).is_err());
    sync.done(1);
    returned
        .recv_timeout(RETURNS)
        .expect("job 2 got past its wait");
    thread.join().unwrap();
    assert_eq!(sync.waiters(), 0);
}

#[test]
fn a_job_whose_predecessor_is_done_returns_at_once() {
    let sync = FrameSync::new();
    sync.begin(2);
    sync.done(0);
    sync.wait_predecessor(1);
    assert!(sync.is_done(0));
    assert!(!sync.is_done(1));
}

#[test]
fn every_waiting_job_is_woken() {
    let sync = Arc::new(FrameSync::new());
    sync.begin(4);
    let waits: Vec<_> = [1, 2, 3].map(|i| wait_on_thread(&sync, i)).into();
    until(|| sync.waiters() == 3);
    for (index, (returned, _)) in waits.iter().enumerate() {
        sync.done(index);
        returned.recv_timeout(RETURNS).expect("woken");
    }
    for (_, thread) in waits {
        thread.join().unwrap();
    }
}

#[test]
fn a_new_frame_starts_with_no_job_done() {
    let sync = Arc::new(FrameSync::new());
    sync.begin(2);
    sync.done(0);
    sync.done(1);
    sync.begin(3);
    assert!((0..3).all(|i| !sync.is_done(i)));
    let (returned, thread) = wait_on_thread(&sync, 1);
    assert!(returned.recv_timeout(BLOCKS).is_err());
    sync.done(0);
    returned.recv_timeout(RETURNS).expect("released");
    thread.join().unwrap();
}

#[test]
fn an_index_past_the_frame_is_ignored() {
    let sync = FrameSync::new();
    sync.begin(2);
    sync.done(5);
    assert!(!sync.is_done(5));
    // Its predecessor is not a job of the frame: nothing to wait for.
    sync.wait_predecessor(7);
    sync.begin(0);
    sync.wait_predecessor(1);
}

#[test]
fn the_hidden_entries_hand_off_and_take_null() {
    let sync = obs_gpu_encode_sync_create();
    assert!(!sync.is_null());
    struct Ptr(*mut obs_core::ffi::gpu_encode_sync::GpuEncodeSync);
    // SAFETY: the hand-off is made for calls from several threads.
    unsafe impl Send for Ptr {}
    // SAFETY: a live hand-off.
    unsafe { obs_gpu_encode_sync_begin(sync, 2) };
    let ptr = Ptr(sync);
    let (tx, rx) = mpsc::channel();
    let thread = thread::spawn(move || {
        let ptr = ptr;
        // SAFETY: live until joined below.
        unsafe { obs_gpu_encode_sync_wait_predecessor(ptr.0, 1) };
        tx.send(()).unwrap();
    });
    assert!(rx.recv_timeout(BLOCKS).is_err());
    // SAFETY: a live hand-off.
    unsafe { obs_gpu_encode_sync_done(sync, 0) };
    rx.recv_timeout(RETURNS).expect("released");
    thread.join().unwrap();
    // SAFETY: NULL is taken; `sync` is destroyed once, nothing else runs.
    unsafe {
        obs_gpu_encode_sync_begin(std::ptr::null(), 1);
        obs_gpu_encode_sync_wait_predecessor(std::ptr::null(), 1);
        obs_gpu_encode_sync_done(std::ptr::null(), 0);
        obs_gpu_encode_sync_destroy(std::ptr::null_mut());
        obs_gpu_encode_sync_destroy(sync);
    }
}
