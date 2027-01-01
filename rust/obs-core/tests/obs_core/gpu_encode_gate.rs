//! Tier 1 for `obs_core::gpu_encode_gate` and its `obs_gpu_encode_gate_*`
//! entries (#7707): the teardown gate of a mix's GPU encoders.
use std::ptr;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use obs_core::ffi::gpu_encode_gate::{
    obs_gpu_encode_gate_add_waiter, obs_gpu_encode_gate_create, obs_gpu_encode_gate_destroy,
    obs_gpu_encode_gate_has_waiters, obs_gpu_encode_gate_lock, obs_gpu_encode_gate_remove_waiter,
    obs_gpu_encode_gate_set_tearing_down, obs_gpu_encode_gate_tearing_down,
    obs_gpu_encode_gate_unlock, obs_gpu_encode_gate_wait, obs_gpu_encode_gate_wake,
};
use obs_core::gpu_encode_gate::TeardownGate;

/// Long enough for a call that should return; a call that should block is
/// given a short look only.
const RETURNS: Duration = Duration::from_secs(5);
const BLOCKS: Duration = Duration::from_millis(50);

#[test]
fn a_new_gate_is_open_and_idle() {
    let gate = TeardownGate::new();
    assert!(!gate.is_locked());
    assert!(!gate.tearing_down());
    assert!(!gate.has_waiters());
    assert_eq!(gate.waiters(), 0);
}

#[test]
fn the_lock_is_held_until_unlocked() {
    let gate = Arc::new(TeardownGate::new());
    gate.lock();
    assert!(gate.is_locked());

    let (tx, rx) = mpsc::channel();
    let other = Arc::clone(&gate);
    let thread = thread::spawn(move || {
        other.lock();
        tx.send(()).unwrap();
        other.unlock();
    });
    assert!(rx.recv_timeout(BLOCKS).is_err(), "a second lock waits");
    gate.unlock();
    rx.recv_timeout(RETURNS).expect("the unlock lets it in");
    thread.join().unwrap();
    assert!(!gate.is_locked());
}

#[test]
fn a_wait_lets_the_lock_go_and_returns_after_a_wake_with_the_lock() {
    let gate = Arc::new(TeardownGate::new());
    let (tx, rx) = mpsc::channel();
    let waiter = Arc::clone(&gate);
    let thread = thread::spawn(move || {
        waiter.lock();
        let woke = waiter.wait();
        tx.send((woke, waiter.is_locked())).unwrap();
        waiter.unlock();
    });

    // The wait let the lock go: this lock gets in.
    let (locked_tx, locked_rx) = mpsc::channel();
    let locker = Arc::clone(&gate);
    let lock_thread = thread::spawn(move || {
        locker.lock();
        locked_tx.send(()).unwrap();
    });
    locked_rx
        .recv_timeout(RETURNS)
        .expect("the wait let the lock go");
    lock_thread.join().unwrap();
    assert!(rx.recv_timeout(BLOCKS).is_err(), "no wake yet");

    assert!(gate.wake());
    assert!(
        rx.recv_timeout(BLOCKS).is_err(),
        "woken, the wait still needs the lock back"
    );
    gate.unlock();
    assert_eq!(rx.recv_timeout(RETURNS).expect("woken"), (true, true));
    thread.join().unwrap();
    assert!(!gate.is_locked());
}

#[test]
fn a_wake_before_the_wait_is_not_kept() {
    let gate = Arc::new(TeardownGate::new());
    assert!(gate.wake(), "a wake with no wait succeeds");

    let (tx, rx) = mpsc::channel();
    let waiter = Arc::clone(&gate);
    let thread = thread::spawn(move || {
        waiter.lock();
        tx.send(waiter.wait()).unwrap();
        waiter.unlock();
    });
    assert!(rx.recv_timeout(BLOCKS).is_err(), "the earlier wake is gone");
    assert!(gate.wake());
    assert_eq!(rx.recv_timeout(RETURNS), Ok(true));
    thread.join().unwrap();
}

#[test]
fn a_wake_releases_every_wait() {
    let gate = Arc::new(TeardownGate::new());
    let (tx, rx) = mpsc::channel();
    let mut threads = Vec::new();
    for _ in 0..3 {
        let waiter = Arc::clone(&gate);
        let tx = tx.clone();
        threads.push(thread::spawn(move || {
            waiter.lock();
            tx.send(()).unwrap();
            let woke = waiter.wait();
            waiter.unlock();
            tx.send(()).unwrap();
            assert!(woke);
        }));
    }
    for _ in 0..3 {
        rx.recv_timeout(RETURNS).expect("each wait started");
    }
    // Each sent before its wait; the lock proves each is now asleep.
    gate.lock();
    gate.unlock();
    assert!(gate.wake());
    for _ in 0..3 {
        rx.recv_timeout(RETURNS).expect("each wait woke");
    }
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn the_flag_is_set_and_cleared() {
    let gate = TeardownGate::new();
    gate.set_tearing_down(true);
    assert!(gate.tearing_down());
    gate.set_tearing_down(false);
    assert!(!gate.tearing_down());
}

#[test]
fn the_waiter_count_goes_up_and_down_and_below_zero() {
    let gate = TeardownGate::new();
    gate.add_waiter();
    gate.add_waiter();
    assert!(gate.has_waiters());
    assert!(!gate.remove_waiter(), "one still waits");
    assert!(gate.remove_waiter(), "none waits any more");
    assert!(!gate.has_waiters());
    assert!(!gate.remove_waiter(), "below zero, as the C long");
    assert_eq!(gate.waiters(), -1);
    assert!(gate.has_waiters());
}

#[test]
fn the_entries_reach_one_gate() {
    let gate = obs_gpu_encode_gate_create();
    assert!(!gate.is_null());
    // SAFETY: the gate of `create()`, destroyed last.
    unsafe {
        obs_gpu_encode_gate_lock(gate);
        assert!(!obs_gpu_encode_gate_tearing_down(gate));
        obs_gpu_encode_gate_set_tearing_down(gate, true);
        assert!(obs_gpu_encode_gate_tearing_down(gate));
        obs_gpu_encode_gate_add_waiter(gate);
        assert!(obs_gpu_encode_gate_has_waiters(gate));
        assert!(obs_gpu_encode_gate_remove_waiter(gate));
        assert!(!obs_gpu_encode_gate_has_waiters(gate));
        assert!(obs_gpu_encode_gate_wake(gate));
        obs_gpu_encode_gate_unlock(gate);
        obs_gpu_encode_gate_destroy(gate);
    }
}

#[test]
fn the_entries_wait_for_a_wake() {
    struct Gate(*mut obs_core::ffi::gpu_encode_gate::GpuEncodeGate);
    // SAFETY: the gate is made for calls from several threads and outlives
    // the thread (joined before destroy).
    unsafe impl Send for Gate {}

    let gate = obs_gpu_encode_gate_create();
    let (tx, rx) = mpsc::channel();
    let waiter = Gate(gate);
    let thread = thread::spawn(move || {
        let waiter = waiter;
        // SAFETY: a live gate (see `Send`).
        unsafe {
            obs_gpu_encode_gate_lock(waiter.0);
            tx.send(obs_gpu_encode_gate_wait(waiter.0)).unwrap();
            obs_gpu_encode_gate_unlock(waiter.0);
        }
    });
    assert!(rx.recv_timeout(BLOCKS).is_err(), "no wake yet");
    // SAFETY: a live gate.
    unsafe {
        obs_gpu_encode_gate_lock(gate);
        assert!(obs_gpu_encode_gate_wake(gate));
        obs_gpu_encode_gate_unlock(gate);
    }
    assert_eq!(rx.recv_timeout(RETURNS), Ok(true));
    thread.join().unwrap();
    // SAFETY: the gate of `create()`, every thread joined.
    unsafe { obs_gpu_encode_gate_destroy(gate) };
}

#[test]
fn null_does_nothing() {
    let null = ptr::null_mut();
    // SAFETY: NULL is allowed everywhere.
    unsafe {
        obs_gpu_encode_gate_lock(null);
        obs_gpu_encode_gate_unlock(null);
        assert!(!obs_gpu_encode_gate_wait(null), "a NULL wait fails at once");
        assert!(obs_gpu_encode_gate_wake(null));
        assert!(!obs_gpu_encode_gate_tearing_down(null));
        obs_gpu_encode_gate_set_tearing_down(null, true);
        assert!(!obs_gpu_encode_gate_tearing_down(null));
        obs_gpu_encode_gate_add_waiter(null);
        assert!(!obs_gpu_encode_gate_has_waiters(null));
        assert!(!obs_gpu_encode_gate_remove_waiter(null));
        obs_gpu_encode_gate_destroy(null);
    }
}
