//! Tier 1 tests for `obs_audio_monitoring::linux_audio` (#6353 Stage C).

use obs_audio_monitoring::linux_audio::{
    AlsaAccessMode, JackRtBridge, VALID_PIPEWIRE_QUANTA, format_node_latency,
    is_zero_copy_planar_f32, select_alsa_access, widen_s24_3le_to_s32,
};

#[test]
fn alsa_access_prefers_mmap_with_rw_fallback() {
    assert_eq!(
        select_alsa_access(true, true, true),
        Some(AlsaAccessMode::MmapInterleaved)
    );
    assert_eq!(
        select_alsa_access(false, true, true),
        Some(AlsaAccessMode::MmapNonInterleaved)
    );
    assert_eq!(
        select_alsa_access(false, false, true),
        Some(AlsaAccessMode::RwInterleaved)
    );
    assert_eq!(select_alsa_access(false, false, false), None);
}

#[test]
fn alsa_s24_3le_widening_matches_s32_left_justified() {
    // Three 24-bit little-endian samples:
    // +1 (0x000001) -> 0x00000100
    // -1 (0xFFFFFF) -> 0xFFFFFF00 (-256)
    // max positive (0x7FFFFF) -> 0x7FFFFF00
    let src = [0x01u8, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F];
    let mut dst = [0i32; 3];
    let n = widen_s24_3le_to_s32(&src, &mut dst);
    assert_eq!(n, 3);
    assert_eq!(dst[0], 0x0000_0100);
    assert_eq!(dst[1], -256);
    assert_eq!(dst[2], 0x7FFF_FF00);
}

#[test]
fn pipewire_node_latency_and_zero_copy_checks() {
    for &q in VALID_PIPEWIRE_QUANTA {
        assert_eq!(format_node_latency(q, 48_000), Some(format!("{q}/48000")));
    }
    assert_eq!(format_node_latency(48, 48_000), None);
    assert_eq!(format_node_latency(64, 0), None);

    assert!(is_zero_copy_planar_f32(true, true, 2, 2));
    assert!(!is_zero_copy_planar_f32(false, true, 2, 2));
    assert!(!is_zero_copy_planar_f32(true, false, 2, 2));
    assert!(!is_zero_copy_planar_f32(true, true, 1, 2));
}

#[test]
fn jack_rt_bridge_decouples_planar_f32_and_zero_fills_underrun() {
    let bridge = JackRtBridge::new(2, 512).expect("valid bridge");
    assert_eq!(bridge.channels(), 2);

    let in_l = [0.25f32, -0.5, 0.75, 1.0];
    let in_r = [-0.25f32, 0.5, -0.75, -1.0];
    let pushed = bridge.push_planar(&[&in_l, &in_r], 123_456_789);
    assert_eq!(pushed, 4);
    assert_eq!(bridge.dropped_frames(), 0);

    let mut out_l = [0.0f32; 4];
    let mut out_r = [0.0f32; 4];
    let (popped, ts) = bridge.pop_planar(&mut [&mut out_l[..], &mut out_r[..]]);
    assert_eq!(popped, 4);
    assert_eq!(ts, 123_456_789);
    assert_eq!(out_l, in_l);
    assert_eq!(out_r, in_r);

    // Output pull when empty zero-fills and counts underrun frames without blocking.
    let mut pull_l = [1.0f32; 4];
    let mut pull_r = [1.0f32; 4];
    let pulled = bridge.pull_output_planar(&mut [&mut pull_l[..], &mut pull_r[..]]);
    assert_eq!(pulled, 0);
    assert_eq!(pull_l, [0.0f32; 4]);
    assert_eq!(pull_r, [0.0f32; 4]);
    assert_eq!(bridge.underrun_frames(), 4);
}
