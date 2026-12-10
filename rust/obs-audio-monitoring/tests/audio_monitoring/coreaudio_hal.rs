//! Tier 1 tests for `obs_audio_monitoring::coreaudio_hal` (#6353 Stage D).

use obs_audio_monitoring::coreaudio_hal::{
    CoreAudioHalRing, VALID_COREAUDIO_BUFFER_FRAMES, build_aggregate_channel_map,
    negotiate_hal_buffer_frames,
};

#[test]
fn coreaudio_buffer_frame_size_clamps_to_device_range() {
    for &frames in VALID_COREAUDIO_BUFFER_FRAMES {
        assert_eq!(negotiate_hal_buffer_frames(frames, 16, 1024), Some(frames));
    }
    assert_eq!(negotiate_hal_buffer_frames(0, 16, 1024), None);
    assert_eq!(negotiate_hal_buffer_frames(32, 64, 512), Some(64));
    assert_eq!(negotiate_hal_buffer_frames(256, 32, 128), Some(128));
    assert_eq!(negotiate_hal_buffer_frames(64, 512, 128), None);
}

#[test]
fn aggregate_device_channel_map_handles_offset_and_bounds() {
    assert_eq!(build_aggregate_channel_map(2, 16, 4), vec![4, 5]);
    assert_eq!(build_aggregate_channel_map(4, 6, 4), vec![4, 5, -1, -1]);
    assert_eq!(build_aggregate_channel_map(2, 2, 10), vec![-1, -1]);
}

#[test]
fn coreaudio_hal_ring_pulls_interleaved_and_zero_fills_underrun() {
    let ring = CoreAudioHalRing::new(2, 512).expect("valid HAL ring");
    assert_eq!(ring.channels(), 2);

    let l = [0.25f32, 0.5, -0.25];
    let r = [-0.5f32, 0.75, 1.0];
    assert_eq!(ring.push_planar(&[&l, &r]), 3);
    assert_eq!(ring.overrun_frames(), 0);

    // Request 5 frames (10 interleaved floats): 3 real frames + 2 zero-filled underrun frames.
    let mut out = [9.0f32; 10];
    let pulled = ring.pull_interleaved(&mut out);
    assert_eq!(pulled, 3);
    assert_eq!(out, [0.25, -0.5, 0.5, 0.75, -0.25, 1.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(ring.underrun_frames(), 2);
}
