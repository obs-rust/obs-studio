//! Tier 1 tests for `obs_audio_monitoring::contiguous_ring` (#6353).

use obs_audio_monitoring::contiguous_ring::{ContiguousSpscFifo, RingBacking};

#[test]
fn mirrored_ring_wraparound_yields_single_contiguous_slice() {
    let fifo = ContiguousSpscFifo::new(1024).expect("valid contiguous ring");
    assert!(fifo.capacity() >= 1024);

    // Advance cursor near the end of the ring so the next write/read wraps across
    // the physical buffer boundary.
    let cap = fifo.capacity();
    let advance = cap - 32;
    let pad = vec![0.25f32; advance];
    assert_eq!(fifo.write(&pad), advance);
    let mut drain = vec![0.0f32; advance];
    assert_eq!(fifo.read(&mut drain), advance);

    // Write 128 frames spanning the wraparound boundary.
    let payload: Vec<f32> = (0..128).map(|i| (i as f32) * 0.005).collect();
    assert_eq!(fifo.write(&payload), 128);
    assert_eq!(fifo.readable_frames(), 128);

    // In MirroredVm mode, reading 128 frames across wraparound MUST deliver all
    // 128 frames in a SINGLE contiguous slice (zero split!).
    let mut observed_len = 0usize;
    let mut observed = Vec::new();
    let consumed = fifo.read_contiguous(128, |slice| {
        observed_len = slice.len();
        observed.extend_from_slice(slice);
    });
    assert_eq!(consumed, 128);
    if fifo.backing() == RingBacking::MirroredVm {
        assert_eq!(
            observed_len, 128,
            "mirrored VM ring must not split across wraparound"
        );
    }
    assert_eq!(observed, payload);
}

#[test]
fn bip_buffer_fallback_handles_wraparound_and_clear() {
    let fifo = ContiguousSpscFifo::new_bip_buffer(256).expect("valid bip buffer");
    assert_eq!(fifo.backing(), RingBacking::BipBuffer);
    assert!(fifo.capacity() >= 256);

    let cap = fifo.capacity();
    let mut expected_counter = 0u32;
    for _round in 0..8 {
        let chunk_len = cap / 3;
        let input: Vec<f32> = (0..chunk_len)
            .map(|_| {
                expected_counter += 1;
                expected_counter as f32
            })
            .collect();
        let written = fifo.write(&input);
        assert_eq!(written, chunk_len);

        let mut out = vec![0.0f32; chunk_len];
        let read = fifo.read(&mut out);
        assert_eq!(read, chunk_len);
        assert_eq!(out, input);
    }

    let extra = [1.0f32; 16];
    assert_eq!(fifo.write(&extra), 16);
    fifo.clear();
    assert_eq!(fifo.readable_frames(), 0);
}
