//! Tier 3: the Rust loops against the original callbacks
//! (`obs-c-oracle/legacy/obs-filters-*.h`), through both C ABIs, over the same
//! planes. Bit-exact, with every NaN compared as one: both sides do the same
//! `f32` operations in the same order.
//!
//! One intentional difference: the expander's gain is never above 0 dB. In a
//! chunk with the same gain throughout, the C skips that limit. A gain above
//! 0 dB needs a state that the expander filter does not reach, so
//! `expander_matches_oracle` does not start with one.

use obs_filters::MAX_AV_PLANES;
use obs_filters::expander::{self, PEAK_DETECT, RMS_DETECT};
use obs_filters::ffi::{
    obs_filters_expander_apply, obs_filters_expander_sample, obs_filters_gain_apply,
    obs_filters_invert_polarity, obs_filters_limiter_analyze, obs_filters_limiter_compress,
    obs_filters_noise_gate_apply, obs_filters_noise_suppress_copy_last,
    obs_filters_noise_suppress_from_i16, obs_filters_noise_suppress_to_i16,
};
use obs_filters::noise_gate::{Params, State};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_gain_filter_audio(data: *mut *mut u8, channels: usize, frames: u32, multiple: f32);
    fn oracle_invert_polarity_filter_audio(data: *mut *mut u8, frames: u32);
    fn oracle_limiter_analyze(
        data: *mut *mut u8,
        channels: usize,
        frames: u32,
        attack_gain: f32,
        release_gain: f32,
        envelope: *mut f32,
        envelope_buf: *mut f32,
    ) -> f32;
    fn oracle_limiter_compress(
        data: *mut *mut u8,
        channels: usize,
        frames: u32,
        envelope_buf: *mut f32,
        threshold: f32,
        slope: f32,
        output_gain: f32,
    );
    fn oracle_compressor_analyze(
        data: *mut *mut u8,
        channels: usize,
        frames: u32,
        attack_gain: f32,
        release_gain: f32,
        envelope: *mut f32,
        envelope_buf: *mut f32,
    ) -> f32;
    fn oracle_compressor_compress(
        data: *mut *mut u8,
        channels: usize,
        frames: u32,
        envelope_buf: *mut f32,
        threshold: f32,
        slope: f32,
        output_gain: f32,
    );
    fn oracle_noise_gate_filter_audio(
        data: *mut *mut u8,
        channels: usize,
        frames: u32,
        params: *const Params,
        state: *mut State,
    );
    fn oracle_noise_gate_layout(layout: *mut usize);
    fn oracle_expander_filter_audio(
        data: *mut *mut u8,
        channels: usize,
        frames: u32,
        params: *const expander::Params,
        runave: *mut f32,
        envelope: *mut f32,
        gain_db: *mut f32,
    );
    fn oracle_expander_sample(
        sample: *mut f32,
        envelope: f32,
        prev_gain: f32,
        params: *const expander::Params,
    ) -> f32;
    fn oracle_expander_layout(layout: *mut usize);
    fn oracle_noise_suppress_to_i16(src: *mut f32, dst: *mut i16, frames: usize);
    fn oracle_noise_suppress_from_i16(src: *mut i16, dst: *mut f32, frames: usize);
    fn oracle_noise_suppress_rnnoise_input(
        src: *mut f32,
        src_frames: u32,
        dst: *mut f32,
        resampled: i32,
    );
    fn oracle_noise_suppress_rnnoise_output(
        src: *mut f32,
        src_frames: u32,
        dst: *mut f32,
        frames: usize,
        resampled: i32,
    );
}

/// Longer than two of the limiter's chunks of 256 frames.
const LIMITER_FRAMES: usize = 600;

/// Run one side on its own copy of `planes` (`None` is a NULL plane).
fn run(
    planes: &[Option<Vec<f32>>],
    channels: usize,
    frames: usize,
    multiple: f32,
    oracle: bool,
) -> Vec<Option<Vec<u32>>> {
    let mut owned: Vec<Option<Vec<f32>>> = planes.to_vec();
    let mut data: [*mut u8; MAX_AV_PLANES] = [core::ptr::null_mut(); MAX_AV_PLANES];
    for (slot, plane) in data.iter_mut().zip(owned.iter_mut()) {
        if let Some(plane) = plane {
            *slot = plane.as_mut_ptr().cast();
        }
    }
    let frames = u32::try_from(frames).expect("small frame count");
    // SAFETY: every non-NULL plane owns at least `frames` floats and
    // `channels` is at most MAX_AV_PLANES, as the C callback assumes.
    unsafe {
        if oracle {
            oracle_gain_filter_audio(data.as_mut_ptr(), channels, frames, multiple);
        } else {
            obs_filters_gain_apply(data.as_ptr(), channels, frames, multiple);
        }
    }
    owned
        .into_iter()
        .map(|plane| plane.map(|p| p.into_iter().map(canonical_bits).collect()))
        .collect()
}

fn sample() -> impl Strategy<Value = f32> {
    prop_oneof![
        8 => -4.0f32..4.0,
        1 => any::<u32>().prop_map(f32::from_bits),
        1 => prop::sample::select(vec![0.0, -0.0, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, f32::MIN_POSITIVE / 8.0]),
    ]
}

fn multiple() -> impl Strategy<Value = f32> {
    prop_oneof![
        2 => Just(1.0f32),
        6 => 0.0f32..32.0,
        1 => any::<u32>().prop_map(f32::from_bits),
        1 => prop::sample::select(vec![0.0, -0.0, -1.0, f32::INFINITY, f32::NAN]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(512)))]

    #[test]
    fn gain_matches_oracle(
        frames in 0usize..64,
        channels in 0usize..=MAX_AV_PLANES,
        present in prop::collection::vec(any::<bool>(), MAX_AV_PLANES),
        samples in prop::collection::vec(sample(), 64 * MAX_AV_PLANES),
        multiple in multiple(),
    ) {
        let planes: Vec<Option<Vec<f32>>> = present
            .iter()
            .zip(samples.chunks(64))
            .map(|(&p, chunk)| p.then(|| chunk.to_vec()))
            .collect();
        let rust = run(&planes, channels, frames, multiple, false);
        let original = run(&planes, channels, frames, multiple, true);
        prop_assert_eq!(rust, original);
    }
}

/// Sample bits with every NaN as one: hosts differ in the payload a NaN
/// operand propagates (MSVC and Wine runs, #7347), not in whether it is NaN.
fn canonical_bits(sample: f32) -> u32 {
    if sample.is_nan() {
        f32::NAN.to_bits()
    } else {
        sample.to_bits()
    }
}

/// Plane pointers of owned buffers, NULL for `None`.
fn pointers(planes: &mut [Option<Vec<f32>>]) -> [*mut u8; MAX_AV_PLANES] {
    let mut data = [core::ptr::null_mut(); MAX_AV_PLANES];
    for (slot, plane) in data.iter_mut().zip(planes) {
        if let Some(plane) = plane {
            *slot = plane.as_mut_ptr().cast();
        }
    }
    data
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().copied().map(canonical_bits).collect()
}

fn plane_bits(planes: &[Option<Vec<f32>>]) -> Vec<Option<Vec<u32>>> {
    planes.iter().map(|p| p.as_deref().map(bits)).collect()
}

/// Up to `MAX_AV_PLANES` planes of a level that is quiet, loud or broken.
fn planes(frames: usize) -> impl Strategy<Value = Vec<Option<Vec<f32>>>> {
    let level = prop_oneof![
        4 => (0.0f32..1.5).prop_flat_map(move |peak| {
            prop::collection::vec(-1.0f32..1.0, frames)
                .prop_map(move |v| v.into_iter().map(|s| s * peak).collect())
        }),
        1 => prop::collection::vec(sample(), frames),
        1 => Just(vec![0.0f32; frames]),
    ];
    prop::collection::vec(prop::option::weighted(0.8, level), MAX_AV_PLANES)
}

/// A coefficient as `limiter_gain_coefficient()` gives it, or any bits.
fn coefficient() -> impl Strategy<Value = f32> {
    prop_oneof![
        8 => 0.0f32..1.0,
        1 => Just(0.0f32),
        1 => any::<u32>().prop_map(f32::from_bits),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    #[test]
    fn invert_polarity_matches_oracle(planes in planes(64), frames in 0u32..=64) {
        let (mut rust, mut original) = (planes.clone(), planes);
        // SAFETY: every non-NULL plane owns 64 floats.
        unsafe {
            obs_filters_invert_polarity(pointers(&mut rust).as_ptr(), frames);
            oracle_invert_polarity_filter_audio(pointers(&mut original).as_mut_ptr(), frames);
        }
        prop_assert_eq!(plane_bits(&rust), plane_bits(&original));
    }

    /// The state goes from one buffer to the next, as in the filter. The C
    /// reads before its buffer with no frames, and its callback returns
    /// before that, so there is at least one.
    #[test]
    fn limiter_analyze_matches_oracle(
        buffers in prop::collection::vec((planes(LIMITER_FRAMES), 1..=LIMITER_FRAMES), 1..4),
        channels in 0usize..=MAX_AV_PLANES,
        attack in coefficient(),
        release in coefficient(),
        initial in prop_oneof![4 => 0.0f32..1.5, 1 => sample()],
    ) {
        let (mut rust_env, mut original_env) = (initial, initial);
        for (mut planes, frames) in buffers {
            let mut data = pointers(&mut planes);
            let count = u32::try_from(frames).expect("small frame count");
            let mut rust_buf = vec![3.0f32; frames];
            let mut original_buf = vec![3.0f32; frames];
            // SAFETY: planes and envelope buffers own at least `frames` floats.
            let (rust_max, original_max) = unsafe {
                (
                    obs_filters_limiter_analyze(
                        data.as_ptr(), channels, count, attack, release,
                        &raw mut rust_env, rust_buf.as_mut_ptr(),
                    ),
                    oracle_limiter_analyze(
                        data.as_mut_ptr(), channels, count, attack, release,
                        &raw mut original_env, original_buf.as_mut_ptr(),
                    ),
                )
            };
            prop_assert_eq!(canonical_bits(rust_max), canonical_bits(original_max));
            prop_assert_eq!(canonical_bits(rust_env), canonical_bits(original_env));
            prop_assert_eq!(bits(&rust_buf), bits(&original_buf));
        }
    }

    #[test]
    fn limiter_compress_matches_oracle(
        planes in planes(LIMITER_FRAMES),
        mut envelope in prop::collection::vec(
            prop_oneof![8 => 0.0f32..2.0, 2 => Just(0.5f32), 1 => sample()],
            LIMITER_FRAMES,
        ),
        frames in 0..=LIMITER_FRAMES,
        channels in 0usize..=MAX_AV_PLANES,
        threshold in prop_oneof![8 => -60.0f32..=0.0, 1 => sample()],
        slope in prop_oneof![4 => Just(1.0f32), 1 => sample()],
        output_gain in multiple(),
    ) {
        let (mut rust, mut original) = (planes.clone(), planes);
        let count = u32::try_from(frames).expect("small frame count");
        // SAFETY: planes and the envelope own at least `frames` floats.
        unsafe {
            obs_filters_limiter_compress(
                pointers(&mut rust).as_ptr(), channels, count, envelope.as_ptr(),
                threshold, slope, output_gain,
            );
            oracle_limiter_compress(
                pointers(&mut original).as_mut_ptr(), channels, count, envelope.as_mut_ptr(),
                threshold, slope, output_gain,
            );
        }
        prop_assert_eq!(plane_bits(&rust), plane_bits(&original));
    }
}

// The compressor runs the limiter's two steps with a slope of its own, and 0
// for a ratio of 1.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    /// The state goes from one buffer to the next, as in the filter. The C
    /// reads before its buffer with no frames, and its callback returns
    /// before that, so there is at least one.
    #[test]
    fn compressor_analyze_matches_oracle(
        buffers in prop::collection::vec((planes(LIMITER_FRAMES), 1..=LIMITER_FRAMES), 1..4),
        channels in 0usize..=MAX_AV_PLANES,
        attack in coefficient(),
        release in coefficient(),
        initial in prop_oneof![4 => 0.0f32..1.5, 1 => sample()],
    ) {
        let (mut rust_env, mut original_env) = (initial, initial);
        for (mut planes, frames) in buffers {
            let mut data = pointers(&mut planes);
            let count = u32::try_from(frames).expect("small frame count");
            let mut rust_buf = vec![3.0f32; frames];
            let mut original_buf = vec![3.0f32; frames];
            // SAFETY: planes and envelope buffers own at least `frames` floats.
            let (rust_max, original_max) = unsafe {
                (
                    obs_filters_limiter_analyze(
                        data.as_ptr(), channels, count, attack, release,
                        &raw mut rust_env, rust_buf.as_mut_ptr(),
                    ),
                    oracle_compressor_analyze(
                        data.as_mut_ptr(), channels, count, attack, release,
                        &raw mut original_env, original_buf.as_mut_ptr(),
                    ),
                )
            };
            prop_assert_eq!(canonical_bits(rust_max), canonical_bits(original_max));
            prop_assert_eq!(canonical_bits(rust_env), canonical_bits(original_env));
            prop_assert_eq!(bits(&rust_buf), bits(&original_buf));
        }
    }

    #[test]
    fn compressor_compress_matches_oracle(
        planes in planes(LIMITER_FRAMES),
        mut envelope in prop::collection::vec(
            prop_oneof![8 => 0.0f32..2.0, 2 => Just(0.5f32), 1 => sample()],
            LIMITER_FRAMES,
        ),
        frames in 0..=LIMITER_FRAMES,
        channels in 0usize..=MAX_AV_PLANES,
        threshold in prop_oneof![8 => -60.0f32..=0.0, 1 => sample()],
        slope in prop_oneof![1 => Just(0.0f32), 4 => 0.0f32..1.0, 1 => sample()],
        output_gain in multiple(),
    ) {
        let (mut rust, mut original) = (planes.clone(), planes);
        let count = u32::try_from(frames).expect("small frame count");
        // SAFETY: planes and the envelope own at least `frames` floats.
        unsafe {
            obs_filters_limiter_compress(
                pointers(&mut rust).as_ptr(), channels, count, envelope.as_ptr(),
                threshold, slope, output_gain,
            );
            oracle_compressor_compress(
                pointers(&mut original).as_mut_ptr(), channels, count, envelope.as_mut_ptr(),
                threshold, slope, output_gain,
            );
        }
        prop_assert_eq!(plane_bits(&rust), plane_bits(&original));
    }
}

#[test]
fn noise_gate_layout_matches_c() {
    use core::mem::offset_of;
    let mut c = [0usize; 15];
    // SAFETY: the probe writes 15 values.
    unsafe { oracle_noise_gate_layout(c.as_mut_ptr()) };
    assert_eq!(
        c,
        [
            size_of::<Params>(),
            align_of::<Params>(),
            offset_of!(Params, open_threshold),
            offset_of!(Params, close_threshold),
            offset_of!(Params, decay_rate),
            offset_of!(Params, attack_rate),
            offset_of!(Params, release_rate),
            offset_of!(Params, hold_time),
            offset_of!(Params, sample_rate_i),
            size_of::<State>(),
            align_of::<State>(),
            offset_of!(State, is_open),
            offset_of!(State, attenuation),
            offset_of!(State, level),
            offset_of!(State, held_time),
        ]
    );
}

/// Longer than two of the noise gate's chunks of 256 frames.
const GATE_FRAMES: usize = 600;

/// No signalling NaN: whether `fmaxf()` ignores one is up to the host's libm.
fn quiet(value: f32) -> f32 {
    if value.is_nan() { f32::NAN } else { value }
}

/// A plane that switches between loud and quiet parts, so the gate opens,
/// holds and closes; now and then with broken samples.
fn gated_plane() -> impl Strategy<Value = Vec<f32>> {
    let parts = prop::collection::vec((1usize..200, prop_oneof![Just(0.0f32), 0.0f32..1.5]), 1..8);
    let noise = prop::collection::vec(-1.0f32..1.0, GATE_FRAMES);
    let broken = prop::collection::vec((0..GATE_FRAMES, sample().prop_map(quiet)), 0..4);
    (parts, noise, prop::option::weighted(0.2, broken)).prop_map(|(parts, noise, broken)| {
        let peaks = parts
            .iter()
            .flat_map(|&(len, peak)| std::iter::repeat_n(peak, len));
        let mut plane: Vec<f32> = noise
            .into_iter()
            .zip(peaks.chain(std::iter::repeat(0.01)))
            .map(|(sample, peak)| sample * peak)
            .collect();
        for (at, value) in broken.into_iter().flatten() {
            plane[at] = value;
        }
        plane
    })
}

/// A value from `usual`, or now and then any float.
fn mostly(usual: impl Strategy<Value = f32> + 'static) -> BoxedStrategy<f32> {
    prop_oneof![30 => usual, 1 => sample().prop_map(quiet)].boxed()
}

fn gate_params() -> impl Strategy<Value = Params> {
    (
        mostly(0.0f32..1.0),
        mostly(0.0f32..0.5),
        mostly(0.0f32..0.05),
        mostly(0.0005f32..1.5),
        mostly(0.0005f32..1.5),
        mostly(0.0f32..100.0),
        mostly(Just(1.0f32)),
    )
        .prop_map(|v| Params {
            open_threshold: v.0,
            close_threshold: v.1,
            decay_rate: v.2,
            attack_rate: v.3,
            release_rate: v.4,
            hold_time: v.5,
            sample_rate_i: v.6,
        })
}

/// A frame that is NaN in every channel gives the peak no value, so the
/// level before it decays once more, also below zero. A NaN in only some
/// channels leaves the others' peak.
#[test]
fn noise_gate_keeps_the_level_over_nan_frames() {
    const NAN: f32 = f32::NAN;
    let params = Params {
        open_threshold: 0.5,
        close_threshold: 0.25,
        decay_rate: 0.125,
        attack_rate: 0.25,
        release_rate: 0.25,
        hold_time: 2.0,
        sample_rate_i: 1.0,
    };
    for channels in 1..=MAX_AV_PLANES {
        for nan_channels in 0..=channels {
            let mut rust: Vec<_> = (0..MAX_AV_PLANES)
                .map(|c| Some(vec![0.0, if c < nan_channels { NAN } else { 0.0 }]))
                .collect();
            let mut original = rust.clone();
            let (mut rust_state, mut original_state) = (State::default(), State::default());
            // SAFETY: every plane owns 2 floats.
            unsafe {
                obs_filters_noise_gate_apply(
                    pointers(&mut rust).as_ptr(),
                    channels,
                    2,
                    &params,
                    &mut rust_state,
                );
                oracle_noise_gate_filter_audio(
                    pointers(&mut original).as_mut_ptr(),
                    channels,
                    2,
                    &params,
                    &mut original_state,
                );
            }
            let case = format!("NaN in {nan_channels} of {channels} channels");
            assert_eq!(
                gate_state_bits(&rust_state),
                gate_state_bits(&original_state),
                "{case}: {rust_state:?}, C {original_state:?}"
            );
            assert_eq!(plane_bits(&rust), plane_bits(&original), "{case}");
        }
    }
}

/// Not -0: which zero `fmaxf()` gives for 0 and -0 is up to the host's libm,
/// and the filter never has one.
fn gate_state() -> impl Strategy<Value = State> {
    let not_negative_zero = |value: f32| if value == 0.0 { 0.0 } else { value };
    (
        any::<bool>(),
        mostly(0.0f32..=1.0).prop_map(not_negative_zero),
        mostly(0.0f32..1.5).prop_map(not_negative_zero),
        mostly(0.0f32..100.0).prop_map(not_negative_zero),
    )
        .prop_map(|(is_open, attenuation, level, held_time)| State {
            is_open,
            attenuation,
            level,
            held_time,
        })
}

fn gate_state_bits(state: &State) -> (bool, [u32; 3]) {
    let floats = [state.attenuation, state.level, state.held_time];
    (state.is_open, floats.map(canonical_bits))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(512)))]

    /// The state goes from one buffer to the next, as in the filter. Every
    /// channel has a plane, as the C callback assumes.
    #[test]
    fn noise_gate_matches_oracle(
        buffers in prop::collection::vec(
            (prop::collection::vec(gated_plane(), MAX_AV_PLANES), 0..=GATE_FRAMES),
            1..4,
        ),
        channels in prop_oneof![2 => Just(2usize), 3 => 0usize..=MAX_AV_PLANES],
        params in gate_params(),
        initial in prop_oneof![1 => Just(State::default()), 2 => gate_state()],
    ) {
        let (mut rust_state, mut original_state) = (initial, initial);
        for (planes, frames) in buffers {
            let mut rust: Vec<_> = planes.into_iter().map(Some).collect();
            let mut original = rust.clone();
            let count = u32::try_from(frames).expect("small frame count");
            // SAFETY: every plane owns GATE_FRAMES floats.
            unsafe {
                obs_filters_noise_gate_apply(
                    pointers(&mut rust).as_ptr(), channels, count, &params, &mut rust_state,
                );
                oracle_noise_gate_filter_audio(
                    pointers(&mut original).as_mut_ptr(), channels, count, &params,
                    &mut original_state,
                );
            }
            prop_assert_eq!(gate_state_bits(&rust_state), gate_state_bits(&original_state));
            prop_assert_eq!(plane_bits(&rust), plane_bits(&original));
        }
    }
}

#[test]
fn expander_layout_matches_c() {
    use core::mem::offset_of;
    use expander::Params;
    let mut c = [0usize; 15];
    // SAFETY: the probe writes 15 values.
    unsafe { oracle_expander_layout(c.as_mut_ptr()) };
    assert_eq!(
        c,
        [
            size_of::<Params>(),
            align_of::<Params>(),
            offset_of!(Params, threshold),
            offset_of!(Params, slope),
            offset_of!(Params, attack_gain),
            offset_of!(Params, inv_attack_gain),
            offset_of!(Params, release_gain),
            offset_of!(Params, inv_release_gain),
            offset_of!(Params, output_gain),
            offset_of!(Params, knee),
            offset_of!(Params, rmscoef),
            offset_of!(Params, detector),
            offset_of!(Params, is_upwcomp),
            usize::try_from(RMS_DETECT).expect("not negative"),
            usize::try_from(PEAK_DETECT).expect("not negative"),
        ]
    );
}

/// The settings the filter's properties allow, now and then with one that is
/// not a number the filter would set. The knee stays small: the C converts
/// the gain to an integer, which is undefined for a huge one.
fn expander_params() -> impl Strategy<Value = expander::Params> {
    let detector =
        prop_oneof![5 => Just(RMS_DETECT), 5 => Just(PEAK_DETECT), 1 => Just(1), 1 => Just(3)];
    let knee = prop_oneof![
        3 => Just(0.0f32),
        12 => 0.0f32..20.0,
        1 => prop::sample::select(vec![-1.0, f32::NAN, f32::INFINITY]),
    ];
    let ballistics = || mostly(prop_oneof![1 => Just(0.0f32), 4 => 0.0f32..1.0, 4 => 0.98f32..1.0]);
    (
        mostly(-60.0f32..=0.0),
        any::<bool>(),
        prop_oneof![1 => Just(0.0f32), 6 => 0.0f32..=1.0],
        mostly(Just(0.0f32)),
        (ballistics(), ballistics(), mostly(0.9f32..1.0)),
        mostly(prop_oneof![1 => Just(1.0f32), 1 => 0.02f32..40.0]),
        knee,
        detector,
    )
        .prop_map(
            |(
                threshold,
                is_upwcomp,
                slope,
                broken,
                (attack, release, rms),
                output,
                knee,
                detector,
            )| {
                let slope = if is_upwcomp { slope } else { slope * -19.0 };
                expander::Params {
                    threshold,
                    slope: slope + broken,
                    attack_gain: attack,
                    inv_attack_gain: 1.0 - attack,
                    release_gain: release,
                    inv_release_gain: 1.0 - release,
                    output_gain: output,
                    knee,
                    rmscoef: rms,
                    detector,
                    is_upwcomp,
                }
            },
        )
}

/// Bits of a state, where -0 is 0: which one `fmaxf()` gives is up to the
/// host's libm, and it does not change a sample.
fn state_bits(state: &[f32]) -> Vec<u32> {
    state
        .iter()
        .map(|&value| canonical_bits(if value == 0.0 { 0.0 } else { value }))
        .collect()
}

/// `runave`, `envelope` and `gain_db` of every channel.
fn expander_state() -> impl Strategy<Value = [Vec<f32>; 3]> {
    let each = |usual: BoxedStrategy<f32>| {
        prop_oneof![
            1 => Just(vec![0.0f32; MAX_AV_PLANES]),
            2 => prop::collection::vec(mostly(usual), MAX_AV_PLANES),
        ]
    };
    (
        each((0.0f32..1.5).boxed()),
        each((0.0f32..1.5).boxed()),
        each((-60.0f32..60.0).boxed()),
    )
        .prop_map(|(runave, envelope, gain_db)| [runave, envelope, gain_db])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(512)))]

    /// The state goes from one buffer to the next, as in the filter.
    #[test]
    fn expander_matches_oracle(
        buffers in prop::collection::vec(
            (
                prop::collection::vec(prop::option::weighted(0.9, gated_plane()), MAX_AV_PLANES),
                0..=GATE_FRAMES,
                prop_oneof![2 => Just(1.0f32), 2 => Just(0.01), 1 => Just(0.0001), 1 => Just(1e18)],
            ),
            1..4,
        ),
        channels in 0usize..=MAX_AV_PLANES,
        params in expander_params(),
        mut initial in expander_state(),
    ) {
        if !params.is_upwcomp {
            // An expander only lowers. Above 0 dB the C forgets its limit in
            // one of its paths, and the Rust does not.
            for gain in &mut initial[2] {
                *gain = if *gain > 0.0 { 0.0 } else { *gain };
            }
        }
        let (mut rust_state, mut original_state) = (initial.clone(), initial);
        for (mut rust, frames, level) in buffers {
            for sample in rust.iter_mut().flatten().flatten() {
                *sample *= level;
            }
            let mut original = rust.clone();
            let count = u32::try_from(frames).expect("small frame count");
            {
                let [a, b, c] = &mut rust_state;
                let [x, y, z] = &mut original_state;
                // SAFETY: every plane owns GATE_FRAMES floats, and the states
                // have a value for each of MAX_AV_PLANES channels.
                unsafe {
                    obs_filters_expander_apply(
                        pointers(&mut rust).as_ptr(), channels, count, &params,
                        a.as_mut_ptr(), b.as_mut_ptr(), c.as_mut_ptr(),
                    );
                    oracle_expander_filter_audio(
                        pointers(&mut original).as_mut_ptr(), channels, count, &params,
                        x.as_mut_ptr(), y.as_mut_ptr(), z.as_mut_ptr(),
                    );
                }
            }
            for (rust, original) in rust_state.iter().zip(&original_state) {
                prop_assert_eq!(state_bits(rust), state_bits(original));
            }
            prop_assert_eq!(plane_bits(&rust), plane_bits(&original));
        }
    }

    #[test]
    fn expander_sample_matches_oracle(
        value in sample().prop_map(quiet),
        envelope in prop_oneof![4 => 0.0f32..1.5, 4 => 0.0f32..0.01, 1 => sample().prop_map(quiet)],
        prev_gain in mostly(-60.0f32..60.0),
        params in expander_params(),
    ) {
        let (mut rust, mut original) = (value, value);
        // SAFETY: every pointer is to a live local.
        let (rust_gain, original_gain) = unsafe {
            (
                obs_filters_expander_sample(&mut rust, envelope, prev_gain, &params),
                oracle_expander_sample(&mut original, envelope, prev_gain, &params),
            )
        };
        prop_assert_eq!(state_bits(&[rust_gain]), state_bits(&[original_gain]));
        prop_assert_eq!(canonical_bits(rust), canonical_bits(original));
    }
}

/// The conversion rounds down to a whole number by hand: every sample whose
/// result changes, and the floats next to it.
#[test]
fn noise_suppress_to_i16_matches_oracle_at_every_step() {
    let mut src: Vec<f32> = (-32_768i16..=32_767)
        .map(|whole| f32::from(whole) / f32::from(i16::MAX))
        .flat_map(|step| [step.next_down(), step, step.next_up()])
        .chain([0.0, -0.0, f32::MIN_POSITIVE, f32::NAN, f32::INFINITY])
        .chain([f32::NEG_INFINITY, f32::MAX, f32::MIN])
        .collect();
    let (mut rust, mut original) = (vec![9i16; src.len()], vec![9i16; src.len()]);
    // SAFETY: all three have the same length.
    unsafe {
        obs_filters_noise_suppress_to_i16(src.as_ptr(), rust.as_mut_ptr(), src.len());
        oracle_noise_suppress_to_i16(src.as_mut_ptr(), original.as_mut_ptr(), src.len());
    }
    for ((sample, rust), original) in src.iter().zip(rust).zip(original) {
        assert_eq!(rust, original, "{sample:e}");
    }
}

/// Every 16 bit sample, once.
#[test]
fn noise_suppress_from_i16_matches_oracle() {
    let mut src: Vec<i16> = (i16::MIN..=i16::MAX).collect();
    let (mut rust, mut original) = (vec![9.0f32; src.len()], vec![9.0f32; src.len()]);
    // SAFETY: the three buffers have the same length.
    unsafe {
        obs_filters_noise_suppress_from_i16(src.as_ptr(), rust.as_mut_ptr(), src.len());
        oracle_noise_suppress_from_i16(src.as_mut_ptr(), original.as_mut_ptr(), src.len());
    }
    assert_eq!(bits(&rust), bits(&original));
}

/// `RNNOISE_FRAME_SIZE`.
const RNNOISE_FRAMES: usize = 480;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(256)))]

    /// No NaN: the C converts it to an integer, which is undefined.
    #[test]
    fn noise_suppress_to_i16_matches_oracle(
        mut src in prop::collection::vec(
            prop_oneof![4 => -1.1f32..1.1, 1 => sample().prop_map(|s| if s.is_nan() { 0.0 } else { s })],
            0..600,
        ),
    ) {
        let (mut rust, mut original) = (vec![9i16; src.len()], vec![9i16; src.len()]);
        // SAFETY: the three buffers have the same length.
        unsafe {
            obs_filters_noise_suppress_to_i16(src.as_ptr(), rust.as_mut_ptr(), src.len());
            oracle_noise_suppress_to_i16(src.as_mut_ptr(), original.as_mut_ptr(), src.len());
        }
        prop_assert_eq!(rust, original);
    }

    /// Into RNNoise and out of it, with a resampler that gives fewer or more
    /// samples than needed, and without one.
    #[test]
    fn noise_suppress_copies_match_oracle(
        mut src in prop::collection::vec(sample(), 960),
        resampled_frames in 0usize..=960,
        frames in 0usize..=1920,
        resampled in any::<bool>(),
        input in any::<bool>(),
    ) {
        let src_frames = if resampled { resampled_frames } else { RNNOISE_FRAMES };
        let dst_frames = if resampled && !input { frames } else { RNNOISE_FRAMES };
        let count = u32::try_from(src_frames).expect("small frame count");
        let (mut rust, mut original) = (vec![9.0f32; dst_frames], vec![9.0f32; dst_frames]);
        let scale = if input { 32768.0 } else { 1.0 / 32768.0 };
        // SAFETY: `src` has at least `src_frames` floats and each target
        // `dst_frames`, which is RNNOISE_FRAMES where the C assumes that.
        unsafe {
            obs_filters_noise_suppress_copy_last(
                src.as_ptr(), src_frames, rust.as_mut_ptr(), dst_frames, scale,
            );
            let (src, dst) = (src.as_mut_ptr(), original.as_mut_ptr());
            if input {
                oracle_noise_suppress_rnnoise_input(src, count, dst, resampled.into());
            } else {
                oracle_noise_suppress_rnnoise_output(src, count, dst, dst_frames, resampled.into());
            }
        }
        prop_assert_eq!(bits(&rust), bits(&original));
    }
}
