//! The sample loop of the expander and the upward compressor
//! (`expander_filter_audio` in `plugins/obs-filters/expander-filter.c.h`).

/// `RMS_DETECT`: [`Params::detector`] for the running mean of the power.
pub const RMS_DETECT: i32 = 0;
/// `PEAK_DETECT`: [`Params::detector`] for the level of each sample.
pub const PEAK_DETECT: i32 = 2;

/// The settings, as `expander_update` derives them. `threshold` and `knee`
/// are in dB, the coefficients are per sample, and each inverse is 1 minus its
/// coefficient.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub threshold: f32,
    pub slope: f32,
    pub attack_gain: f32,
    pub inv_attack_gain: f32,
    pub release_gain: f32,
    pub inv_release_gain: f32,
    pub output_gain: f32,
    pub knee: f32,
    pub rmscoef: f32,
    pub detector: i32,
    pub is_upwcomp: bool,
}

/// What one channel carries from one buffer to the next.
#[derive(Debug)]
pub struct State<'a> {
    /// The running mean of the power.
    pub runave: &'a mut f32,
    /// The level of the last sample.
    pub envelope: &'a mut f32,
    /// The gain of the last sample in dB.
    pub gain_db: &'a mut f32,
}

/// `process_sample`: scale `sample` by the exact gain for `envelope`, and
/// return that gain in dB.
pub fn step(sample: &mut f32, envelope: f32, prev_gain: f32, params: &Params) -> f32 {
    let _ = (sample, envelope, prev_gain, params);
    todo!("port process_sample (#7696)")
}

/// Expand or compress one channel in place.
pub fn apply(plane: &mut [f32], params: &Params, state: State<'_>) {
    let _ = (plane, params, state);
    todo!("port expander_filter_audio (#7696)")
}
