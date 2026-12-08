//! Tier 1 tests for `obs_audio_monitoring::spsc_fifo`.

use obs_audio_monitoring::spsc_fifo::SpscFifo;

#[test]
fn spsc_fifo_roundtrip_and_wraparound() {
    let fifo = SpscFifo::new(16).expect("valid capacity");
    assert!(fifo.capacity() >= 16);
    assert_eq!(fifo.readable_frames(), 0);
    assert!(fifo.writable_frames() >= 16);

    let input: Vec<f32> = (0..12).map(|i| i as f32 * 0.25).collect();
    assert_eq!(fifo.write(&input), 12);
    assert_eq!(fifo.readable_frames(), 12);

    let mut out = [0.0f32; 8];
    assert_eq!(fifo.read(&mut out), 8);
    assert_eq!(&out, &input[..8]);

    // Wrap around the ring boundary.
    let second: Vec<f32> = (100..112).map(|i| i as f32).collect();
    assert_eq!(fifo.write(&second), 12);
    assert_eq!(fifo.readable_frames(), 16);

    let mut out2 = [0.0f32; 20];
    assert_eq!(fifo.read(&mut out2), 16);
    assert_eq!(&out2[..4], &input[8..12]);
    assert_eq!(&out2[4..16], &second[..]);
    // Trailing underrun frames are zero-filled.
    assert_eq!(&out2[16..20], &[0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn spsc_fifo_discard_and_clear() {
    let fifo = SpscFifo::new(8).expect("valid capacity");
    assert_eq!(fifo.write(&[1.0, 2.0, 3.0, 4.0, 5.0]), 5);
    assert!(fifo.discard(2));
    assert_eq!(fifo.readable_frames(), 3);
    assert!(!fifo.discard(4));
    fifo.clear();
    assert_eq!(fifo.readable_frames(), 0);
}
