//! Tier 1 tests for `obs_audio_monitoring::monitoring_mix`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use obs_audio_monitoring::contiguous_ring::ContiguousSpscFifo;
use obs_audio_monitoring::monitoring_mix::{
    ClockSourceMode, HardwareClockCoordinator, MonitoringMixEngine, MonitoringMixSource,
    SourceAudioTiming, is_valid_mix_period,
};

#[test]
fn monitoring_mix_sums_volumes_and_clamps_nans() {
    let mut engine = MonitoringMixEngine::new(48_000, 2, 4).expect("valid engine");
    let src_a = engine.add_source(false);
    let src_b = engine.add_source(false);

    let a_l = [0.5f32, 0.9, -0.8, f32::NAN];
    let a_r = [0.25f32, -0.5, 0.4, 0.1];
    let b_l = [0.25f32, 0.8, -0.7, 0.2];
    let b_r = [0.5f32, -0.8, 0.9, 0.2];

    engine.push_audio(src_a, &[&a_l, &a_r], SourceAudioTiming::default());
    engine.push_audio(src_b, &[&b_l, &b_r], SourceAudioTiming::default());

    let mut out_l = [99.0f32; 4];
    let mut out_r = [99.0f32; 4];
    let mixed = engine.mix_block(
        &[(src_a, 1.0), (src_b, 0.5)],
        &mut [&mut out_l[..], &mut out_r[..]],
    );
    assert_eq!(mixed, 4);
    assert!((out_l[0] - 0.625).abs() < 1e-6);
    assert_eq!(out_l[1], 1.0); // 0.9 + 0.4 clamped to 1.0
    assert_eq!(out_l[2], -1.0); // -0.8 - 0.35 clamped to -1.0
    assert_eq!(out_l[3], 0.0); // NaN clamped to 0.0
    assert!((out_r[0] - 0.5).abs() < 1e-6);
    assert!((out_r[1] - (-0.9)).abs() < 1e-6);
    assert!((out_r[2] - 0.85).abs() < 1e-6);
    assert!((out_r[3] - 0.2).abs() < 1e-6);
}

#[test]
fn monitoring_mix_clock_driven_sub_256_pull_quanta() {
    assert!(!is_valid_mix_period(0));
    assert!(!is_valid_mix_period(48));
    assert!(!is_valid_mix_period(2048));
    for period in [32usize, 64, 128, 256] {
        assert!(is_valid_mix_period(period));
        let mut engine = MonitoringMixEngine::new(48_000, 2, 256).expect("valid engine");
        assert!(engine.set_block_size(period));
        assert_eq!(engine.block_size(), period);
        let src = engine.add_source(false);
        let l: Vec<f32> = (0..period).map(|i| (i as f32) / (period as f32)).collect();
        let r: Vec<f32> = (0..period).map(|i| -(i as f32) / (period as f32)).collect();
        engine.push_audio(src, &[&l, &r], SourceAudioTiming::default());

        let mut out_l = vec![0.0f32; period];
        let mut out_r = vec![0.0f32; period];
        let pulled =
            engine.pull_frames(period, &[(src, 1.0)], &mut [&mut out_l[..], &mut out_r[..]]);
        assert_eq!(pulled, period);
        for i in 0..period {
            assert!((out_l[i] - l[i]).abs() < 1e-6);
            assert!((out_r[i] - r[i]).abs() < 1e-6);
        }
    }
}

#[test]
fn monitoring_mix_hardware_clock_mode_switching_prevents_double_dispatch() {
    let coord = HardwareClockCoordinator::new(256);
    assert_eq!(coord.mode(), ClockSourceMode::Timer);
    assert!(coord.should_timer_dispatch());
    assert_eq!(coord.period_frames(), 256);
    assert_eq!(coord.active_hw_clocks(), 0);

    // Registering a 64-frame hardware clock switches to HardwarePull and pauses timer dispatch.
    assert!(coord.acquire(64));
    assert_eq!(coord.mode(), ClockSourceMode::HardwarePull);
    assert!(!coord.should_timer_dispatch());
    assert_eq!(coord.period_frames(), 64);
    assert_eq!(coord.active_hw_clocks(), 1);

    // A second 32-frame clock lowers period cleanly; invalid periods are rejected.
    assert!(!coord.acquire(48));
    assert!(coord.acquire(32));
    assert_eq!(coord.period_frames(), 32);
    assert_eq!(coord.active_hw_clocks(), 2);

    // Releasing one keeps HardwarePull active; releasing the last restores Timer mode.
    coord.release();
    assert_eq!(coord.mode(), ClockSourceMode::HardwarePull);
    assert!(!coord.should_timer_dispatch());
    coord.release();
    assert_eq!(coord.mode(), ClockSourceMode::Timer);
    assert!(coord.should_timer_dispatch());
    assert_eq!(coord.active_hw_clocks(), 0);
}

#[test]
fn monitoring_mix_mirrored_ring_ffi_round_trip() {
    use obs_audio_monitoring::ffi::monitoring_mix::{
        obs_monitoring_mix_ring_create, obs_monitoring_mix_ring_destroy,
        obs_monitoring_mix_ring_is_mirrored, obs_monitoring_mix_ring_read,
        obs_monitoring_mix_ring_readable, obs_monitoring_mix_ring_write,
    };

    let ring = obs_monitoring_mix_ring_create(2048);
    assert!(!ring.is_null());

    // SAFETY: `ring` is freshly allocated and owned exclusively by this test.
    unsafe {
        let _mirrored = obs_monitoring_mix_ring_is_mirrored(ring);
        let input: Vec<f32> = (0..128).map(|i| (i as f32) * 0.01).collect();
        let written = obs_monitoring_mix_ring_write(ring, input.as_ptr(), input.len() as u32);
        assert_eq!(written, 128);
        assert_eq!(obs_monitoring_mix_ring_readable(ring), 128);

        let mut output = vec![0.0f32; 128];
        let read = obs_monitoring_mix_ring_read(ring, output.as_mut_ptr(), output.len() as u32);
        assert_eq!(read, 128);
        assert_eq!(output, input);
        assert_eq!(obs_monitoring_mix_ring_readable(ring), 0);

        obs_monitoring_mix_ring_destroy(ring);
    }
}

#[test]
fn monitoring_mix_unequal_plane_lengths_preserve_lr_lockstep() {
    let source = MonitoringMixSource::new(48_000, 2, false).expect("valid source");

    // Packet 1 has 8 frames on L and only 4 frames on R. Both channel rings
    // must advance by the same count (min across all channels) so L/R never
    // become permanently offset in sample time (#8115).
    let pkt1_l = [0.25f32; 8];
    let pkt1_r = [-0.25f32; 4];
    source.push_audio(&[&pkt1_l, &pkt1_r], SourceAudioTiming::default());

    let pkt2_l = [0.5f32, 0.6, 0.7, 0.8];
    let pkt2_r = [-0.5f32, -0.6, -0.7, -0.8];
    source.push_audio(&[&pkt2_l, &pkt2_r], SourceAudioTiming::default());

    let mut out_l = [0.0f32; 4];
    let mut out_r = [0.0f32; 4];
    let n1 = source.mix_into(4, 1.0, &mut [&mut out_l[..], &mut out_r[..]]);
    assert_eq!(n1, 4);
    for i in 0..4 {
        assert!((out_l[i] - 0.25).abs() < 1e-6);
        assert!((out_r[i] + 0.25).abs() < 1e-6);
    }

    out_l.fill(0.0);
    out_r.fill(0.0);
    let n2 = source.mix_into(4, 1.0, &mut [&mut out_l[..], &mut out_r[..]]);
    assert_eq!(n2, 4);
    for i in 0..4 {
        assert!(
            (out_l[i] - pkt2_l[i]).abs() < 1e-6,
            "L/R channel desync at frame {i}: out_l={}, out_r={}",
            out_l[i],
            out_r[i]
        );
        assert!(
            (out_r[i] - pkt2_r[i]).abs() < 1e-6,
            "L/R channel desync at frame {i}: out_l={}, out_r={}",
            out_l[i],
            out_r[i]
        );
    }

    // Both channel rings must now be drained with no orphaned frames on L.
    out_l.fill(0.0);
    out_r.fill(0.0);
    assert_eq!(
        source.mix_into(4, 1.0, &mut [&mut out_l[..], &mut out_r[..]]),
        0
    );
}

#[test]
fn monitoring_mix_short_output_plane_preserves_lr_lockstep() {
    let source = MonitoringMixSource::new(48_000, 2, false).expect("valid source");

    let in_l = [0.1f32, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
    let in_r = [-0.1f32, -0.2, -0.3, -0.4, -0.5, -0.6, -0.7, -0.8];
    source.push_audio(&[&in_l, &in_r], SourceAudioTiming::default());

    let mut out_l = [0.0f32; 8];
    let mut out_r = [0.0f32; 4];
    let n1 = source.mix_into(8, 1.0, &mut [&mut out_l[..], &mut out_r[..]]);
    assert_eq!(n1, 4);
    for i in 0..4 {
        assert!((out_l[i] - in_l[i]).abs() < 1e-6);
        assert!((out_r[i] - in_r[i]).abs() < 1e-6);
    }

    out_l.fill(0.0);
    out_r.fill(0.0);
    let n2 = source.mix_into(4, 1.0, &mut [&mut out_l[..4], &mut out_r[..]]);
    assert_eq!(n2, 4);
    for i in 0..4 {
        assert!((out_l[i] - in_l[4 + i]).abs() < 1e-6);
        assert!((out_r[i] - in_r[4 + i]).abs() < 1e-6);
    }
}

#[test]
fn monitoring_mix_concurrent_backpressure_preserves_lr_lockstep() {
    let source = Arc::new(MonitoringMixSource::new(48_000, 2, false).expect("valid source"));
    let done = Arc::new(AtomicBool::new(false));

    let producer_source = Arc::clone(&source);
    let producer_done = Arc::clone(&done);
    let producer = thread::spawn(move || {
        let mut l = [0.0f32; 256];
        let mut r = [0.0f32; 256];
        for block in 0..256u32 {
            for i in 0..256usize {
                let sample = (((block as usize * 256 + i) % 997) as f32 + 1.0) * 0.0009;
                l[i] = sample;
                r[i] = -sample;
            }
            producer_source.push_audio(&[&l[..], &r[..]], SourceAudioTiming::default());
        }
        producer_done.store(true, Ordering::Release);
    });

    let mut out_l = [0.0f32; 256];
    let mut out_r = [0.0f32; 256];
    let quanta = [32usize, 64, 128, 256];
    let mut quantum_idx = 0usize;
    let mut total_mixed = 0usize;
    // The consumer can be preempted between an empty mix and its look at
    // `done`, long enough for the producer to push every block (a loaded
    // Windows runner did, #8304). Model that stall the first time the mix
    // comes back empty: wait for the producer to finish before going on.
    let mut stalled_once = false;

    loop {
        // Read done before the mix: an empty mix that started after the
        // producer finished means the ring is drained.
        let producer_finished = done.load(Ordering::Acquire);
        let q = quanta[quantum_idx % quanta.len()];
        quantum_idx += 1;
        out_l[..q].fill(0.0);
        out_r[..q].fill(0.0);
        let n = source.mix_into(q, 1.0, &mut [&mut out_l[..q], &mut out_r[..q]]);
        for i in 0..n {
            assert!(
                (out_l[i] + out_r[i]).abs() < 1e-6,
                "concurrent L/R desync at frame {}: L={}, R={}",
                total_mixed + i,
                out_l[i],
                out_r[i]
            );
        }
        total_mixed += n;
        if n == 0 {
            if !stalled_once {
                stalled_once = true;
                while !done.load(Ordering::Acquire) {
                    thread::yield_now();
                }
            }
            if producer_finished {
                break;
            }
            thread::yield_now();
        }
    }

    producer.join().expect("producer thread panicked");
    assert!(total_mixed > 0);
}

#[test]
fn monitoring_mix_video_delay_backpressure_preserves_lr_lockstep() {
    let source = MonitoringMixSource::new(48_000, 2, true).expect("valid source");

    // Push past the 16384-frame ring capacity through the video-delay flat
    // packet path so `write_flat_packet_to_fifos` hits backpressure.
    let mut l = [0.0f32; 256];
    let mut r = [0.0f32; 256];
    for block in 0..80u64 {
        for i in 0..256usize {
            let sample = (((block as usize * 256 + i) % 509) as f32 + 1.0) * 0.0015;
            l[i] = sample;
            r[i] = -sample;
        }
        let ts = 1_000_000_000u64 + block * 5_333_333;
        source.push_audio(
            &[&l[..], &r[..]],
            SourceAudioTiming {
                timestamp: ts,
                now_ns: ts,
                last_frame_ts: ts,
                sync_offset: 0,
                decouple_audio: false,
            },
        );
    }

    let mut out_l = [0.0f32; 256];
    let mut out_r = [0.0f32; 256];
    let mut total_mixed = 0usize;
    loop {
        out_l.fill(0.0);
        out_r.fill(0.0);
        let n = source.mix_into(256, 1.0, &mut [&mut out_l[..], &mut out_r[..]]);
        if n == 0 {
            break;
        }
        for i in 0..n {
            assert!(
                (out_l[i] + out_r[i]).abs() < 1e-6,
                "video-delay L/R desync at frame {}: L={}, R={}",
                total_mixed + i,
                out_l[i],
                out_r[i]
            );
        }
        total_mixed += n;
    }
    assert!(total_mixed > 0);
}

#[test]
fn monitoring_mix_asymmetric_fifo_free_space_writes_equal_frames() {
    // Bip-buffer of min_frames=64 rounds capacity to 128 -> usable capacity 127.
    let fifo_l = ContiguousSpscFifo::new_bip_buffer(64).expect("valid fifo");
    let fifo_r = ContiguousSpscFifo::new_bip_buffer(64).expect("valid fifo");
    let cap = fifo_r.capacity();
    let prefill = cap - 24;
    let prefill_samples = vec![0.1f32; prefill];
    assert_eq!(fifo_r.write(&prefill_samples), prefill);
    assert_eq!(fifo_l.writable_frames(), cap);
    assert_eq!(fifo_r.writable_frames(), 24);

    let source =
        MonitoringMixSource::from_fifos(48_000, vec![fifo_l, fifo_r], false).expect("valid source");
    let l = [0.5f32; 48];
    let r = [-0.5f32; 48];
    source.push_audio(&[&l[..], &r[..]], SourceAudioTiming::default());

    // Both channels must advance by exactly 24 frames (min writable across channels).
    assert_eq!(source.channel_readable_frames(0), 24);
    assert_eq!(source.channel_readable_frames(1), prefill + 24);
}

#[test]
fn monitoring_mix_asymmetric_fifo_video_delay_writes_equal_frames() {
    let fifo_l = ContiguousSpscFifo::new_bip_buffer(64).expect("valid fifo");
    let fifo_r = ContiguousSpscFifo::new_bip_buffer(64).expect("valid fifo");
    let cap = fifo_r.capacity();
    let prefill = cap - 24;
    let prefill_samples = vec![0.1f32; prefill];
    assert_eq!(fifo_r.write(&prefill_samples), prefill);

    let source =
        MonitoringMixSource::from_fifos(48_000, vec![fifo_l, fifo_r], true).expect("valid source");
    let l = [0.5f32; 48];
    let r = [-0.5f32; 48];
    let ts = 1_000_000_000u64;
    source.push_audio(
        &[&l[..], &r[..]],
        SourceAudioTiming {
            timestamp: ts,
            now_ns: ts,
            last_frame_ts: ts,
            sync_offset: 0,
            decouple_audio: false,
        },
    );

    // `write_flat_packet_to_fifos` must also bound by min writable across channels.
    assert_eq!(source.channel_readable_frames(0), 24);
    assert_eq!(source.channel_readable_frames(1), prefill + 24);
}

#[test]
fn monitoring_mix_asymmetric_fifo_readable_bounds_mix_into_by_min_channel() {
    let fifo_l = ContiguousSpscFifo::new_bip_buffer(64).expect("valid fifo");
    let fifo_r = ContiguousSpscFifo::new_bip_buffer(64).expect("valid fifo");
    let l_data: Vec<f32> = (0..40).map(|i| (i as f32 + 1.0) * 0.01).collect();
    let r_data: Vec<f32> = (0..16).map(|i| -(i as f32 + 1.0) * 0.01).collect();
    assert_eq!(fifo_l.write(&l_data), 40);
    assert_eq!(fifo_r.write(&r_data), 16);

    let source =
        MonitoringMixSource::from_fifos(48_000, vec![fifo_l, fifo_r], false).expect("valid source");
    let mut out_l = [0.0f32; 32];
    let mut out_r = [0.0f32; 32];
    let mixed = source.mix_into(32, 1.0, &mut [&mut out_l[..], &mut out_r[..]]);
    assert_eq!(mixed, 16);
    for i in 0..16 {
        assert!((out_l[i] - l_data[i]).abs() < 1e-6);
        assert!((out_r[i] - r_data[i]).abs() < 1e-6);
    }
    assert_eq!(source.channel_readable_frames(0), 24);
    assert_eq!(source.channel_readable_frames(1), 0);
}
