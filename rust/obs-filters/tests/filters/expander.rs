//! Tier 1 for the expander and the upward compressor (#7696). Levels are
//! checked within 0.01 %: the loop uses a fast logarithm.

use obs_filters::MAX_AV_PLANES;
use obs_filters::expander::{PEAK_DETECT, Params, RMS_DETECT, State, apply, step};
use obs_filters::ffi::{obs_filters_expander_apply, obs_filters_expander_sample};

/// Ratio 2:1 below -40 dB, no ballistics: each sample gets its own gain.
const EXPANDER: Params = Params {
    threshold: -40.0,
    slope: -1.0,
    attack_gain: 0.0,
    inv_attack_gain: 1.0,
    release_gain: 0.0,
    inv_release_gain: 1.0,
    output_gain: 1.0,
    knee: 0.0,
    rmscoef: 0.5,
    detector: PEAK_DETECT,
    is_upwcomp: false,
};

/// Ratio 0.5:1 between -60 and -20 dB, with a knee of 10 dB.
const UPWARD: Params = Params {
    threshold: -20.0,
    slope: 0.5,
    knee: 10.0,
    is_upwcomp: true,
    ..EXPANDER
};

fn mul(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

/// Run one plane from `state` (`runave`, `envelope`, `gain_db`).
fn run(plane: &mut [f32], params: &Params, state: &mut [f32; 3]) {
    let [runave, envelope, gain_db] = state;
    let state = State {
        runave,
        envelope,
        gain_db,
    };
    apply(plane, params, state);
}

/// The output level in dB of a steady input level.
fn steady(db: f32, params: &Params) -> f32 {
    let mut plane = [mul(db); 8];
    run(&mut plane, params, &mut [0.0; 3]);
    20.0 * plane[7].log10()
}

fn near(got: f32, want: f32) {
    assert!((got - want).abs() < 1e-3, "{got} dB, expected {want} dB");
}

#[test]
fn the_expander_lowers_what_is_below_the_threshold() {
    near(steady(-50.0, &EXPANDER), -60.0);
    near(steady(-41.0, &EXPANDER), -42.0);
    near(steady(-39.0, &EXPANDER), -39.0);
    // At most 60 dB down.
    let gate = Params {
        slope: -9.0,
        ..EXPANDER
    };
    near(steady(-55.0, &gate), -115.0);
}

#[test]
fn the_upward_compressor_raises_what_is_below_the_threshold() {
    near(steady(-40.0, &UPWARD), -30.0);
    near(steady(-5.0, &UPWARD), -5.0);
    // The middle of the knee: slope * (knee / 2)^2 / (2 * knee).
    near(steady(-20.0, &UPWARD), -20.0 + 0.5 * 25.0 / 20.0);
    // Close to -60 dB it fades out, so noise is not raised.
    near(steady(-55.0, &UPWARD), -52.5);
    near(steady(-70.0, &UPWARD), -70.0);
}

#[test]
fn above_the_threshold_only_the_output_gain_applies() {
    let loud = Params {
        output_gain: 0.5,
        ..EXPANDER
    };
    for params in [
        loud,
        Params {
            threshold: -40.0,
            ..UPWARD
        },
    ] {
        let mut plane: Vec<f32> = (0..600)
            .map(|i| if i % 2 == 0 { 0.5 } else { -0.25 })
            .collect();
        let want: Vec<f32> = plane.iter().map(|s| s * params.output_gain).collect();
        run(&mut plane, &params, &mut [0.0; 3]);
        assert_eq!(plane, want);
    }
}

/// A ratio of 1:1 has no gain, also in silence, where the level is -inf dB.
#[test]
fn a_ratio_of_one_passes_silence_and_signal() {
    let unity = Params {
        slope: 0.0,
        attack_gain: 0.9,
        inv_attack_gain: 0.1,
        ..EXPANDER
    };
    let mut state = [0.0; 3];
    run(&mut [0.0; 300], &unity, &mut state);
    assert_eq!(state[2], 0.0);
    let mut plane = [0.25f32, -0.25];
    run(&mut plane, &unity, &mut state);
    assert_eq!(plane, [0.25, -0.25]);
}

#[test]
fn the_gain_follows_attack_and_release() {
    let slow = Params {
        attack_gain: 0.5,
        inv_attack_gain: 0.5,
        release_gain: 0.75,
        inv_release_gain: 0.25,
        ..EXPANDER
    };
    // Silence asks for -60 dB, at the release rate.
    let mut sample = 0.0;
    assert_eq!(step(&mut sample, 0.0, 0.0, &slow), -15.0);
    // A loud sample asks for 0 dB, at the attack rate.
    let mut sample = 1.0;
    assert_eq!(step(&mut sample, 1.0, -12.0, &slow), -6.0);
    assert!((sample - mul(-6.0)).abs() < 1e-6);

    let mut state = [0.0, 0.0, -12.0];
    run(&mut [1.0], &slow, &mut state);
    assert_eq!(state[2], -6.0);
}

#[test]
fn the_rms_detector_averages_the_power() {
    let rms = Params {
        detector: RMS_DETECT,
        ..EXPANDER
    };
    let mut state = [0.0; 3];
    run(&mut [0.5, 0.5], &rms, &mut state);
    // 0.25 halved, then 0.5 * 0.125 + 0.5 * 0.25.
    assert_eq!(state[0], 0.1875);
    assert_eq!(state[1], 0.1875f32.sqrt());
}

/// A power that overflows, and is NaN from the next sample on, is not a level:
/// the exact path hears silence there.
#[test]
fn an_overflowing_power_takes_the_exact_path() {
    let rms = Params {
        detector: RMS_DETECT,
        rmscoef: 0.0,
        ..EXPANDER
    };
    let mut plane = [2e19f32, 0.5, 0.5];
    let mut state = [0.0; 3];
    run(&mut plane, &rms, &mut state);
    assert!(state[0].is_nan());
    assert_eq!((state[1], state[2]), (0.0, -60.0));
    assert_eq!(plane[0], 2e19);
    assert!((plane[2] - 0.0005).abs() < 1e-8);
}

/// The detector of the C's enum that nothing sets any more hears silence.
#[test]
fn an_unknown_detector_hears_silence() {
    let none = Params {
        detector: 3,
        ..EXPANDER
    };
    let mut plane = [1.0f32; 4];
    let mut state = [0.5, 0.5, 0.0];
    run(&mut plane, &none, &mut state);
    assert_eq!(state, [0.0, 0.0, -60.0]);
    assert!((plane[3] - 0.001).abs() < 1e-8);
}

/// In silence the state reaches exactly 0, not the slow subnormal range.
#[test]
fn the_state_does_not_decay_into_subnormals() {
    let rms = Params {
        detector: RMS_DETECT,
        attack_gain: 0.9,
        inv_attack_gain: 0.1,
        rmscoef: 0.9,
        ..EXPANDER
    };
    let mut state = [0.25, 0.5, -20.0];
    run(&mut [0.5; 2000], &rms, &mut state);
    assert_eq!(state[2], 0.0);
    run(&mut [0.0; 2000], &rms, &mut state);
    assert_eq!((state[0], state[1]), (0.0, 0.0));
}

/// Also not when it starts from a gain it would not reach by itself.
#[test]
fn the_expander_never_raises_a_sample() {
    let slow = Params {
        release_gain: 0.999,
        inv_release_gain: 0.001,
        ..EXPANDER
    };
    for frames in [1, 4, 300] {
        let mut plane = vec![1e-6f32; frames];
        run(&mut plane, &slow, &mut [0.0, 0.0, 48.0]);
        assert!(
            plane.iter().all(|&sample| sample <= 1e-6),
            "{frames} frames"
        );
    }
}

/// Two buffers give what one gives: the state is all that carries over.
#[test]
fn the_state_carries_over_to_the_next_buffer() {
    let signal: Vec<f32> = (0..512).map(|i| (i as f32 * 0.1).sin() * 0.02).collect();
    for params in [EXPANDER, UPWARD] {
        let params = Params {
            detector: RMS_DETECT,
            release_gain: 0.9,
            inv_release_gain: 0.1,
            ..params
        };
        let (mut whole, mut parts) = (signal.clone(), signal.clone());
        let (mut whole_state, mut parts_state) = ([0.0; 3], [0.0; 3]);
        run(&mut whole, &params, &mut whole_state);
        for part in parts.chunks_mut(256) {
            run(part, &params, &mut parts_state);
        }
        assert_eq!(whole, parts);
        assert_eq!(whole_state, parts_state);
        assert_ne!(whole, signal);
    }
}

#[test]
fn a_missing_plane_keeps_its_state() {
    let mut planes = [[mul(-50.0); 4]; 2];
    let [first, last] = &mut planes;
    let mut data = [core::ptr::null_mut::<u8>(); MAX_AV_PLANES];
    data[0] = first.as_mut_ptr().cast();
    data[2] = last.as_mut_ptr().cast();
    let (mut runave, mut envelope, mut gain_db) = ([7.0f32; 3], [7.0f32; 3], [-7.0f32; 3]);
    // SAFETY: planes 0 and 2 own 4 floats, and there is a state for 3 channels.
    unsafe {
        obs_filters_expander_apply(
            data.as_ptr(),
            3,
            4,
            &EXPANDER,
            runave.as_mut_ptr(),
            envelope.as_mut_ptr(),
            gain_db.as_mut_ptr(),
        );
    }
    assert_eq!(planes[0], planes[1]);
    near(20.0 * planes[0][3].log10(), -60.0);
    assert_eq!((runave[1], envelope[1], gain_db[1]), (7.0, 7.0, -7.0));
    assert_ne!(gain_db[0], -7.0);
    assert_eq!(gain_db[0], gain_db[2]);
}

#[test]
fn null_arguments_and_no_frames_change_nothing() {
    let mut plane = [0.001f32; 4];
    let mut data = [core::ptr::null_mut::<u8>(); MAX_AV_PLANES];
    data[0] = plane.as_mut_ptr().cast();
    let (data, null) = (data.as_ptr(), core::ptr::null_mut());
    let (mut a, mut b, mut c) = (1.0f32, 2.0f32, 3.0f32);
    let (pa, pb, pc) = (&raw mut a, &raw mut b, &raw mut c);
    // SAFETY: every pointer is NULL or valid for one channel of 4 frames.
    unsafe {
        obs_filters_expander_apply(core::ptr::null(), 1, 4, &EXPANDER, pa, pb, pc);
        obs_filters_expander_apply(data, 1, 4, core::ptr::null(), pa, pb, pc);
        obs_filters_expander_apply(data, 1, 4, &EXPANDER, null, pb, pc);
        obs_filters_expander_apply(data, 1, 4, &EXPANDER, pa, null, pc);
        obs_filters_expander_apply(data, 1, 4, &EXPANDER, pa, pb, null);
        obs_filters_expander_apply(data, 1, 0, &EXPANDER, pa, pb, pc);
        assert_eq!(
            obs_filters_expander_sample(null, 1.0, -3.0, &EXPANDER),
            -3.0
        );
        assert_eq!(
            obs_filters_expander_sample(pa, 1.0, -3.0, core::ptr::null()),
            -3.0
        );
    }
    assert_eq!((a, b, c), (1.0, 2.0, 3.0));
    assert_eq!(plane, [0.001; 4]);
}
