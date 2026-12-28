//! Tier 1 of the gate between `obs_source_output_audio()` and the core's
//! audio output (#7877): a close waits for the packets inside and keeps new
//! ones out without making them wait. Real resets are in
//! `test_reset_audio2.c`.
use obs_core::source_output_gate::OutputGate;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_secs(20);

#[test]
fn a_new_gate_is_closed() {
    let gate = OutputGate::new();
    assert!(!gate.is_open());
    assert!(gate.enter().is_none());
    assert_eq!(gate.inside(), 0);
}

#[test]
fn an_open_gate_counts_the_packets_inside() {
    let gate = OutputGate::new();
    gate.open();
    let first = gate.enter().unwrap();
    let second = gate.enter().unwrap();
    assert_eq!(gate.inside(), 2);
    drop(first);
    assert_eq!(gate.inside(), 1);
    drop(second);
    assert_eq!(gate.inside(), 0);
}

#[test]
fn a_close_waits_for_the_packet_inside() {
    let gate = OutputGate::new();
    gate.open();
    let closed = AtomicBool::new(false);
    let (waits, waiting) = mpsc::channel();
    thread::scope(|scope| {
        let inside = gate.enter().unwrap();
        scope.spawn(|| {
            waits.send(()).unwrap();
            gate.close();
            closed.store(true, SeqCst);
        });
        waiting.recv_timeout(LONG).unwrap();
        // Long enough for a close that does not wait to get past it.
        thread::sleep(Duration::from_millis(50));
        assert!(!closed.load(SeqCst));
        drop(inside);
    });
    assert!(closed.load(SeqCst));
    assert_eq!(gate.inside(), 0);
}

#[test]
fn a_closing_gate_turns_new_packets_back_at_once() {
    let gate = OutputGate::new();
    gate.open();
    let (waits, waiting) = mpsc::channel();
    thread::scope(|scope| {
        let inside = gate.enter().unwrap();
        scope.spawn(|| {
            waits.send(()).unwrap();
            gate.close();
        });
        waiting.recv_timeout(LONG).unwrap();
        let deadline = Instant::now() + LONG;
        while gate.is_open() {
            assert!(Instant::now() < deadline, "the gate never closed");
            thread::yield_now();
        }
        // The close is still waiting for `inside`, and a new packet does not
        // wait for it.
        assert!(gate.enter().is_none());
        assert_eq!(gate.inside(), 1);
        drop(inside);
    });
}

#[test]
fn a_closed_gate_opens_again() {
    let gate = OutputGate::new();
    gate.open();
    gate.close();
    assert!(gate.enter().is_none());
    gate.open();
    assert!(gate.enter().is_some());
    assert_eq!(gate.inside(), 0);
}

#[test]
fn a_close_with_nothing_inside_returns_at_once() {
    let gate = OutputGate::new();
    gate.close();
    gate.open();
    gate.close();
    assert!(!gate.is_open());
}

/// Packets sent without pause from several threads never get in after a
/// close has returned, and never hold it up for long.
#[test]
fn a_close_beats_a_stream_of_packets() {
    let gate = OutputGate::new();
    gate.open();
    let stop = AtomicBool::new(false);
    let closed = AtomicBool::new(false);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !stop.load(SeqCst) {
                    if let Some(inside) = gate.enter() {
                        assert!(!closed.load(SeqCst), "a packet got in after the close");
                        drop(inside);
                    }
                }
            });
        }
        thread::sleep(Duration::from_millis(20));
        let started = Instant::now();
        gate.close();
        closed.store(true, SeqCst);
        assert!(started.elapsed() < LONG);
        thread::sleep(Duration::from_millis(20));
        stop.store(true, SeqCst);
    });
    assert_eq!(gate.inside(), 0);
}

/// Each output opened after a close is a new generation (#8195); opening an
/// open gate is not, and a packet inside reads the generation it entered on.
#[test]
fn each_reopen_starts_a_new_generation() {
    let gate = OutputGate::new();
    assert_eq!(gate.generation(), 0);
    gate.open();
    assert_eq!(gate.generation(), 1);
    gate.open();
    assert_eq!(gate.generation(), 1);
    {
        let inside = gate.enter().unwrap();
        assert_eq!(inside.generation(), 1);
    }
    gate.close();
    assert_eq!(gate.generation(), 1);
    assert!(gate.enter().is_none());
    gate.open();
    assert_eq!(gate.generation(), 2);
    assert_eq!(gate.enter().unwrap().generation(), 2);
}
