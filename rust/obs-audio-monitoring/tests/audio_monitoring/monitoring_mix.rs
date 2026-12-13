//! Tier 1 tests for `obs_audio_monitoring::monitoring_mix`.

use obs_audio_monitoring::monitoring_mix::{
    ClockSourceMode, HardwareClockCoordinator, MonitoringMixEngine, SourceAudioTiming,
    is_valid_mix_period,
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
