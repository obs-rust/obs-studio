//! Tier 1 of the size gate (#7763): a destroy waits for the readers inside and
//! for nothing else. Real canvases are in `test_canvas_lifetimes.c`.
use obs_core::canvas_size_gate::SizeGate;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const LONG: Duration = Duration::from_secs(20);

#[test]
fn a_destroy_waits_for_the_reader_inside() {
    let gate = SizeGate::new();
    let freed = AtomicBool::new(false);
    let (waits, waiting) = mpsc::channel();
    thread::scope(|scope| {
        let inside = gate.read();
        scope.spawn(|| {
            waits.send(()).unwrap();
            gate.wait_for_readers();
            freed.store(true, SeqCst);
        });
        waiting.recv_timeout(LONG).unwrap();
        // Long enough for a wait that does not wait to get past it.
        thread::sleep(Duration::from_millis(50));
        assert!(!freed.load(SeqCst));
        drop(inside);
    });
    assert!(freed.load(SeqCst));
}

#[test]
fn readers_do_not_wait_for_each_other() {
    let gate = SizeGate::new();
    let (entered, both) = mpsc::channel();
    thread::scope(|scope| {
        let _inside = gate.read();
        scope.spawn(|| {
            let _second = gate.read();
            entered.send(()).unwrap();
        });
        both.recv_timeout(LONG).unwrap();
    });
}

#[test]
fn a_destroy_alone_does_not_wait() {
    let gate = SizeGate::default();
    gate.wait_for_readers();
    drop(gate.read());
    gate.wait_for_readers();
}

/// Constant reads from several threads do not hold up a destroy, and no reader
/// that saw an owner is inside after the wait.
#[test]
fn a_destroy_gets_through_constant_reads() {
    let gate = SizeGate::new();
    let stop = AtomicBool::new(false);
    let owned = AtomicBool::new(true);
    let using = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !stop.load(SeqCst) {
                    let _inside = gate.read();
                    if owned.load(SeqCst) {
                        using.fetch_add(1, SeqCst);
                        std::hint::spin_loop();
                        using.fetch_sub(1, SeqCst);
                    }
                }
            });
        }
        let mut late = 0;
        for _ in 0..2000 {
            owned.store(false, SeqCst);
            gate.wait_for_readers();
            late += using.load(SeqCst);
            owned.store(true, SeqCst);
        }
        stop.store(true, SeqCst);
        assert_eq!(late, 0);
    });
}
