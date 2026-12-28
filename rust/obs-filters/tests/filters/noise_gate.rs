//! Tier 1 for the noise gate (#7696). The cases mirror the noise gate part of
//! the unchanged `test/cmocka/test_filters_dsp_parity.c`, plus the edges it
//! leaves out.

use obs_filters::MAX_AV_PLANES;
use obs_filters::ffi::obs_filters_noise_gate_apply;
use obs_filters::noise_gate::{Params, State, apply};

/// Opens above 0.5, closes below 0.25. Opening and closing take 4 frames, and
/// the gate holds for 2.
const PARAMS: Params = Params {
    open_threshold: 0.5,
    close_threshold: 0.25,
    decay_rate: 0.125,
    attack_rate: 0.25,
    release_rate: 0.25,
    hold_time: 2.0,
    sample_rate_i: 1.0,
};

const OPEN: State = State {
    is_open: true,
    attenuation: 1.0,
    level: 1.0,
    held_time: 0.0,
};

#[test]
fn a_quiet_signal_stays_out() {
    let mut plane = [0.4f32, -0.4, 0.4, -0.4];
    let mut state = State::default();
    apply(&mut [Some(&mut plane)], &PARAMS, &mut state);
    assert_eq!(plane.map(f32::abs), [0.0; 4]);
    assert!(!state.is_open);
    assert_eq!((state.attenuation, state.held_time), (0.0, 4.0));
}

#[test]
fn a_loud_signal_opens_the_gate_at_the_attack_rate() {
    let mut plane = [1.0f32; 6];
    let mut state = State::default();
    apply(&mut [Some(&mut plane)], &PARAMS, &mut state);
    // The level starts below the close threshold, so the first frame opens
    // the gate and closes it again.
    assert_eq!(plane, [0.0, 0.25, 0.5, 0.75, 1.0, 1.0]);
    assert!(state.is_open);
    assert_eq!((state.attenuation, state.level), (1.0, 0.875));
}

#[test]
fn the_threshold_itself_does_not_open_the_gate() {
    let mut plane = [0.5f32; 4];
    let mut state = State::default();
    apply(&mut [Some(&mut plane)], &PARAMS, &mut state);
    assert!(!state.is_open);
    assert_eq!(plane, [0.0; 4]);
}

/// After the last loud frame the level decays to the close threshold, the
/// gate holds, and then it closes at the release rate.
#[test]
fn an_open_gate_holds_and_then_closes() {
    let mut plane = [0.1f32; 16];
    let mut state = OPEN;
    apply(&mut [Some(&mut plane)], &PARAMS, &mut state);
    let gain = plane.map(|sample| sample / 0.1);
    // The level is below 0.25 from frame 7 on; frames 7 and 8 are held.
    assert_eq!(gain[..9], [1.0; 9]);
    assert_eq!(gain[9..13], [0.75, 0.5, 0.25, 0.0]);
    assert_eq!(gain[13..], [0.0; 3]);
    assert!(!state.is_open);
    assert_eq!(state.attenuation, 0.0);
}

#[test]
fn the_loudest_channel_opens_the_gate_for_all() {
    let mut quiet = [0.1f32; 8];
    let mut loud = [-1.0f32; 8];
    let mut state = State::default();
    apply(
        &mut [Some(&mut quiet), Some(&mut loud)],
        &PARAMS,
        &mut state,
    );
    assert!(state.is_open);
    assert_eq!((quiet[7], loud[7]), (0.1, -1.0));
}

/// The state goes on across buffers and across the chunks of 256 frames.
#[test]
fn one_buffer_is_the_same_as_many() {
    let signal: Vec<f32> = (0..1000u16)
        .map(|i| if i % 400 < 150 { 0.9 } else { 0.01 } * if i % 2 == 0 { 1.0 } else { -1.0 })
        .collect();
    let params = Params {
        decay_rate: 0.01,
        attack_rate: 0.02,
        release_rate: 0.005,
        hold_time: 20.0,
        ..PARAMS
    };
    let (mut whole, mut whole_state) = (signal.clone(), State::default());
    apply(&mut [Some(&mut whole)], &params, &mut whole_state);
    for size in [1, 7, 256, 300] {
        let (mut parts, mut state) = (signal.clone(), State::default());
        for part in parts.chunks_mut(size) {
            apply(&mut [Some(part)], &params, &mut state);
        }
        assert_eq!((&parts, state), (&whole, whole_state), "{size} frames");
    }
}

/// Without any other channel, a NaN is no level at all: the one before it
/// decays once more, also below zero, where silence would hold it.
#[test]
fn a_frame_of_only_nan_lets_the_level_decay() {
    let mut plane = [0.0, f32::NAN];
    let mut state = State::default();
    apply(&mut [Some(&mut plane)], &PARAMS, &mut state);
    assert_eq!(state.level, -0.25);
}

/// A NaN next to a good channel does not count for the level, and stays in
/// its own sample.
#[test]
fn a_nan_does_not_reach_the_state() {
    let mut broken = [1.0f32; 300];
    broken[270] = f32::NAN;
    let mut steady = [1.0f32; 300];
    let mut state = OPEN;
    apply(
        &mut [Some(&mut broken), Some(&mut steady)],
        &PARAMS,
        &mut state,
    );
    assert_eq!(
        state,
        State {
            level: 0.875,
            ..OPEN
        }
    );
    assert!(broken[270].is_nan());
    assert_eq!((broken[299], steady[299]), (1.0, 1.0));
}

#[test]
fn an_infinite_sample_keeps_the_gate_open() {
    let mut plane = [0.0f32; 300];
    plane[0] = f32::INFINITY;
    let mut state = OPEN;
    apply(&mut [Some(&mut plane)], &PARAMS, &mut state);
    assert!(state.is_open);
    assert_eq!((state.attenuation, state.level), (1.0, f32::INFINITY));
}

#[test]
fn a_missing_plane_is_skipped() {
    let mut loud = [1.0f32; 8];
    let mut state = State::default();
    apply(&mut [None, Some(&mut loud), None], &PARAMS, &mut state);
    assert!(state.is_open);
    assert_eq!(loud[7], 1.0);
}

#[test]
fn ffi_ignores_null_arguments_and_empty_buffers() {
    let mut plane = [1.0f32; 4];
    let mut data = [core::ptr::null_mut::<u8>(); MAX_AV_PLANES];
    data[0] = plane.as_mut_ptr().cast();
    let mut state = State::default();
    let (null_data, null_params) = (core::ptr::null(), core::ptr::null());
    // SAFETY: every pointer is NULL or valid for the 4 frames of the plane.
    unsafe {
        obs_filters_noise_gate_apply(null_data, 1, 4, &PARAMS, &mut state);
        obs_filters_noise_gate_apply(data.as_ptr(), 1, 4, null_params, &mut state);
        obs_filters_noise_gate_apply(data.as_ptr(), 1, 4, &PARAMS, core::ptr::null_mut());
        obs_filters_noise_gate_apply(data.as_ptr(), 0, 4, &PARAMS, &mut state);
        obs_filters_noise_gate_apply(data.as_ptr(), 1, 0, &PARAMS, &mut state);
    }
    assert_eq!((plane, state), ([1.0; 4], State::default()));
}
