//! Tier 1 tests for `obs_audio_monitoring::triple_buffer` (#6353).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use obs_audio_monitoring::triple_buffer::TripleBuffer;

#[test]
fn triple_buffer_publishes_latest_snapshot_without_locks() {
    let tb = TripleBuffer::new([0i32; 8]);
    assert_eq!(tb.read(), [0i32; 8]);

    tb.publish([1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(tb.read(), [1, 2, 3, 4, 5, 6, 7, 8]);

    // Multiple publishes before a read keep the newest snapshot.
    tb.publish([10; 8]);
    tb.publish([20; 8]);
    assert_eq!(tb.read(), [20; 8]);
    // Reading again without new publishes returns the last published snapshot.
    assert_eq!(tb.read(), [20; 8]);
}

#[test]
fn triple_buffer_concurrent_writer_and_reader_never_tear() {
    let tb = Arc::new(TripleBuffer::new([0u64; 4]));
    let done = Arc::new(AtomicBool::new(false));

    let writer_tb = Arc::clone(&tb);
    let writer_done = Arc::clone(&done);
    let writer = thread::spawn(move || {
        for seq in 1u64..=20_000 {
            writer_tb.publish([seq, seq, seq, seq]);
        }
        writer_done.store(true, Ordering::Release);
    });

    let mut last_seq = 0u64;
    while !done.load(Ordering::Acquire) {
        let snap = tb.read();
        assert_eq!(snap[0], snap[1]);
        assert_eq!(snap[1], snap[2]);
        assert_eq!(snap[2], snap[3]);
        assert!(
            snap[0] >= last_seq,
            "snapshot went backwards: {} < {}",
            snap[0],
            last_seq
        );
        last_seq = snap[0];
    }
    writer.join().expect("writer thread");
    let final_snap = tb.read();
    assert_eq!(final_snap, [20_000u64; 4]);
}
