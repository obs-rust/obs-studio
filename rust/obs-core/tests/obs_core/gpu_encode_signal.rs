//! Tier 1 for `obs-core::gpu_encode_signal` and its hidden entries (#7707):
//! the signals of a mix's GPU encode thread.
use std::ptr;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use obs_core::ffi::gpu_encode_signal::{
    obs_gpu_encode_signal_busy, obs_gpu_encode_signal_create, obs_gpu_encode_signal_destroy,
    obs_gpu_encode_signal_idle, obs_gpu_encode_signal_post, obs_gpu_encode_signal_stop,
    obs_gpu_encode_signal_wait, obs_gpu_encode_signal_wait_idle,
};
use obs_core::gpu_encode_signal::EncodeSignal;

const BLOCKS: Duration = Duration::from_millis(100);
const RETURNS: Duration = Duration::from_secs(5);

fn wait_on_thread(signal: &Arc<EncodeSignal>) -> (mpsc::Receiver<bool>, thread::JoinHandle<()>) {
    let signal = Arc::clone(signal);
    let (tx, rx) = mpsc::channel();
    let thread = thread::spawn(move || {
        tx.send(signal.wait()).unwrap();
    });
    (rx, thread)
}

fn wait_idle_on_thread(signal: &Arc<EncodeSignal>) -> (mpsc::Receiver<()>, thread::JoinHandle<()>) {
    let signal = Arc::clone(signal);
    let (tx, rx) = mpsc::channel();
    let thread = thread::spawn(move || {
        signal.wait_idle();
        tx.send(()).unwrap();
    });
    (rx, thread)
}

#[test]
fn a_new_signal_is_idle_not_stopped_with_no_post() {
    let signal = EncodeSignal::new();
    assert!(signal.is_idle());
    assert!(!signal.stopped());
    assert_eq!(signal.posts(), 0);
    signal.wait_idle();
}

#[test]
fn each_post_lets_one_wait_through() {
    let signal = EncodeSignal::new();
    signal.post();
    signal.post();
    assert_eq!(signal.posts(), 2);
    assert!(signal.wait());
    assert!(signal.wait());
    assert_eq!(signal.posts(), 0);
}

#[test]
fn a_wait_blocks_until_the_next_post() {
    let signal = Arc::new(EncodeSignal::new());
    let (rx, thread) = wait_on_thread(&signal);
    assert!(rx.recv_timeout(BLOCKS).is_err());
    signal.post();
    assert!(rx.recv_timeout(RETURNS).unwrap());
    thread.join().unwrap();
}

#[test]
fn stop_wakes_the_wait_and_says_stop() {
    let signal = Arc::new(EncodeSignal::new());
    let (rx, thread) = wait_on_thread(&signal);
    assert!(rx.recv_timeout(BLOCKS).is_err());
    signal.stop();
    assert!(!rx.recv_timeout(RETURNS).unwrap());
    thread.join().unwrap();
    assert!(signal.stopped());
}

#[test]
fn a_post_before_the_stop_is_not_encoded_after_it() {
    let signal = EncodeSignal::new();
    signal.post();
    signal.stop();
    assert!(!signal.wait());
    assert!(!signal.wait());
    assert_eq!(signal.posts(), 0);
}

#[test]
fn wait_idle_blocks_while_busy() {
    let signal = Arc::new(EncodeSignal::new());
    signal.busy();
    assert!(!signal.is_idle());
    let (first, a) = wait_idle_on_thread(&signal);
    let (second, b) = wait_idle_on_thread(&signal);
    assert!(first.recv_timeout(BLOCKS).is_err());
    assert!(second.recv_timeout(Duration::ZERO).is_err());
    signal.idle();
    first.recv_timeout(RETURNS).unwrap();
    second.recv_timeout(RETURNS).unwrap();
    a.join().unwrap();
    b.join().unwrap();
    assert!(signal.is_idle());
}

#[test]
fn the_entries_drive_one_signal() {
    let signal = obs_gpu_encode_signal_create();
    assert!(!signal.is_null());
    // SAFETY: a live signal from `create()`, destroyed last.
    unsafe {
        obs_gpu_encode_signal_wait_idle(signal);
        obs_gpu_encode_signal_post(signal);
        assert!(obs_gpu_encode_signal_wait(signal));
        obs_gpu_encode_signal_busy(signal);
        obs_gpu_encode_signal_idle(signal);
        obs_gpu_encode_signal_wait_idle(signal);
        obs_gpu_encode_signal_stop(signal);
        assert!(!obs_gpu_encode_signal_wait(signal));
        obs_gpu_encode_signal_destroy(signal);
    }
}

#[test]
fn null_does_nothing_and_its_wait_is_false() {
    // SAFETY: NULL is allowed everywhere.
    unsafe {
        obs_gpu_encode_signal_post(ptr::null());
        obs_gpu_encode_signal_stop(ptr::null());
        obs_gpu_encode_signal_busy(ptr::null());
        obs_gpu_encode_signal_idle(ptr::null());
        obs_gpu_encode_signal_wait_idle(ptr::null());
        assert!(!obs_gpu_encode_signal_wait(ptr::null()));
        obs_gpu_encode_signal_destroy(ptr::null_mut());
    }
}
