//! The sample loop of the expander and the upward compressor
//! (`expander_filter_audio` in `plugins/obs-filters/expander-filter.c.h`).
//!
//! Each chunk of a channel goes through three steps: the level of every
//! sample, the gain that level asks for, and the attack and release that lead
//! to it. A chunk with a broken sample, setting or state takes the exact path,
//! [`step`] by step. The arithmetic is the C's, operation for operation and in
//! the same order, with one exception: the expander's gain is never above
//! 0 dB here. The C skips that limit for a chunk with the same gain
//! throughout, but a gain above 0 dB needs a state the filter does not reach.

#![allow(
    clippy::excessive_precision,
    reason = "the constants have the digits of the C"
)]

use crate::math::{all_finite, db_to_mul, max_or_second, min_or_second, mul_to_db};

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

/// `EXPANDER_CHUNK_FRAMES`.
const CHUNK_FRAMES: usize = 256;
/// `EXPANDER_SUBNORMAL_FLOOR`: a power below this is silence.
const SUBNORMAL_FLOOR: f32 = 1e-30;
/// `EXPANDER_GAIN_ZERO_EPS`: a gain in dB closer to 0 than this is 0.
const GAIN_ZERO_EPS: f32 = 1e-12;
/// The lowest gain of the expander, and the level at which the upward
/// compressor has faded out, in dB.
const FLOOR_DB: f32 = -60.0;
/// `1 / (20 * log10(2))`: dB to a power of two.
const DB_TO_LOG2: f32 = 0.166_096_404_744_368_12;

/// `expander_fast_log2f`: a polynomial for a positive normal `x`, at most
/// 6.29e-7 off.
#[inline(always)]
fn fast_log2(x: f32) -> f32 {
    const SQRT_HALF: u32 = 0x3f35_04f3;
    let adjusted = x.to_bits().wrapping_add(0x3f80_0000 - SQRT_HALF);
    let exponent = (adjusted >> 23) as i32 - 127;
    let mantissa = f32::from_bits((adjusted & 0x007f_ffff) + SQRT_HALF);
    let f = mantissa - 1.0;
    let mut p = 0.168_186_591f32;
    p = p * f - 0.267_963_871;
    p = p * f + 0.296_119_557;
    p = p * f - 0.359_524_455;
    p = p * f + 0.480_613_125;
    p = p * f - 0.721_360_179;
    p = p * f + 1.442_696_52;
    exponent as f32 + f * p
}

/// `expander_fast_exp2f`: a polynomial for `x` in -126..=126, exactly 1 at 0
/// and at most 2.14e-7 off, relative.
#[inline(always)]
fn fast_exp2(x: f32) -> f32 {
    /// 2^23: from here on a float has no fraction, and its low bits count
    /// whole numbers.
    const WHOLE: f32 = 8_388_608.0;
    let shifted = x + 126.0;
    // `shifted` cut to a whole number. `as i32` does the same, but it checks
    // the range of every value, which makes the loop twice as slow.
    let nearest = (shifted + WHOLE) - WHOLE;
    let whole = if nearest > shifted {
        nearest - 1.0
    } else {
        nearest
    };
    let f = shifted - whole;
    let mut p = 0.001_788_368_74f32;
    p = p * f + 0.009_199_387_6;
    p = p * f + 0.055_657_054_4;
    p = p * f + 0.240_207_194;
    p = p * f + 0.693_147_568;
    let scale = f32::from_bits(((whole + WHOLE).to_bits() + 1) << 23);
    (1.0 + f * p) * scale
}

/// `process_sample`: scale `sample` by the exact gain for `envelope`, and
/// return that gain in dB.
pub fn step(sample: &mut f32, envelope: f32, prev_gain: f32, params: &Params) -> f32 {
    let Params {
        threshold,
        slope,
        knee,
        ..
    } = *params;
    let level = mul_to_db(envelope);
    let mut below = threshold - level;
    let mut prev_gain = prev_gain;
    let mut target = 0.0;

    if params.is_upwcomp {
        if level <= (threshold + FLOOR_DB) / 2.0 {
            let above_floor = level - FLOOR_DB;
            below = if above_floor > 0.0 { above_floor } else { 0.0 };
        }
        prev_gain = prev_gain.max(0.0);
        if threshold - knee / 2.0 >= level {
            target = slope * below;
        }
        if level > threshold - knee / 2.0 && threshold + knee / 2.0 > level {
            let x = below + knee / 2.0;
            target = slope * (x * x) / (2.0 * knee);
        }
    } else if slope != 0.0 && below > 0.0 {
        // Not for a slope of 0: in silence `below` is infinite.
        target = (slope * below).max(FLOOR_DB);
    }

    let gain_db = if target > prev_gain {
        params.attack_gain * prev_gain + params.inv_attack_gain * target
    } else {
        params.release_gain * prev_gain + params.inv_release_gain * target
    };

    let unity = if params.is_upwcomp {
        gain_db == 0.0
    } else {
        // NaN too, as in the C.
        !matches!(gain_db.partial_cmp(&0.0), Some(core::cmp::Ordering::Less))
    };
    let gain = if unity { 1.0 } else { db_to_mul(gain_db) };
    *sample *= gain * params.output_gain;
    gain_db
}

/// The state of a channel while it is processed.
#[derive(Clone, Copy)]
struct Channel {
    runave: f32,
    envelope: f32,
    gain_db: f32,
}

/// `expander_process_chunk_exact`.
fn apply_exact(chunk: &mut [f32], params: &Params, channel: &mut Channel) {
    let mut levels = [0.0f32; CHUNK_FRAMES];
    let levels = &mut levels[..chunk.len()];
    match params.detector {
        RMS_DETECT => {
            let inv_rmscoef = 1.0 - params.rmscoef;
            for (index, (level, sample)) in levels.iter_mut().zip(&*chunk).enumerate() {
                channel.runave = params.rmscoef * channel.runave + inv_rmscoef * (sample * sample);
                // The C guards only the first square root against a negative
                // mean.
                let mean = if index == 0 {
                    channel.runave.max(0.0)
                } else {
                    channel.runave
                };
                *level = 0.0f32.max(mean.sqrt());
            }
        }
        PEAK_DETECT => {
            for (level, sample) in levels.iter_mut().zip(&*chunk) {
                *level = 0.0f32.max(sample.abs());
            }
            if let Some(last) = chunk.last() {
                channel.runave = last * last;
            }
        }
        _ => channel.runave = 0.0,
    }
    if let Some(&last) = levels.last() {
        channel.envelope = last;
    }
    for (sample, &level) in chunk.iter_mut().zip(&*levels) {
        channel.gain_db = step(sample, level, channel.gain_db, params);
    }
}

/// What the fast path needs of valid settings. `above` and `floor` are in the
/// detector's unit: a level, or a power for RMS.
struct Curve {
    /// Above this no gain is asked for.
    above: f32,
    /// Below this the expander asks for its lowest gain, and the upward
    /// compressor for none.
    floor: f32,
    half_knee: f32,
    hi_knee: f32,
    lo_knee: f32,
    mid_floor: f32,
    inv_two_knee: f32,
    log2_to_db: f32,
}

impl Curve {
    /// `None` for settings that only the exact path handles.
    fn new(params: &Params) -> Option<Self> {
        let Params {
            threshold,
            slope,
            knee,
            ..
        } = *params;
        let is_rms = params.detector == RMS_DETECT;
        let coefficient = |value: f32| (0.0..=1.0).contains(&value);
        let valid = (is_rms || params.detector == PEAK_DETECT)
            && coefficient(params.rmscoef)
            && coefficient(params.attack_gain)
            && coefficient(params.release_gain)
            && params.output_gain.is_finite()
            && (FLOOR_DB..=0.0).contains(&threshold)
            && if params.is_upwcomp {
                knee >= 0.0 && (0.0..=1.0).contains(&slope)
            } else {
                (-20.0..=0.0).contains(&slope)
            };
        if !valid {
            return None;
        }

        let mut curve = Self {
            above: 0.0,
            floor: 0.0,
            half_knee: 0.0,
            hi_knee: 0.0,
            lo_knee: 0.0,
            mid_floor: 0.0,
            inv_two_knee: 0.0,
            // 20 * log10(2), and half of it for a power.
            log2_to_db: if is_rms {
                3.010_299_956_639_812
            } else {
                6.020_599_913_279_624
            },
        };
        if params.is_upwcomp {
            curve.half_knee = knee * 0.5;
            curve.hi_knee = threshold + curve.half_knee;
            curve.lo_knee = threshold - curve.half_knee;
            curve.mid_floor = (threshold + FLOOR_DB) * 0.5;
            if knee > 0.0 {
                curve.inv_two_knee = 1.0 / (2.0 * knee);
            }
            curve.above = db_to_mul(curve.hi_knee) * 1.0001;
            curve.floor = db_to_mul(min_or_second(FLOOR_DB, curve.lo_knee)) * 0.9999;
        } else {
            curve.above = db_to_mul(threshold) * 1.0001;
            if slope < 0.0 {
                curve.floor = db_to_mul(threshold - FLOOR_DB / slope) * 0.9999;
            }
        }
        if is_rms {
            curve.above *= curve.above;
            curve.floor *= curve.floor;
        }
        Some(curve)
    }

    /// The level in dB, for a detector value the logarithm takes.
    #[inline(always)]
    fn db(&self, detected: f32) -> f32 {
        fast_log2(detected) * self.log2_to_db
    }

    /// The expander's gain for a level in dB.
    #[inline(always)]
    fn expand(&self, level: f32, params: &Params) -> f32 {
        let below = max_or_second(params.threshold - level, 0.0);
        max_or_second(params.slope * below, FLOOR_DB)
    }

    /// The upward compressor's gain for a level in dB.
    #[inline(always)]
    fn compress(&self, level: f32, params: &Params) -> f32 {
        let below = if level <= self.mid_floor {
            max_or_second(level - FLOOR_DB, 0.0)
        } else {
            params.threshold - level
        };
        let x = below + self.half_knee;
        if level >= self.hi_knee {
            0.0
        } else if self.lo_knee >= level {
            params.slope * below
        } else {
            params.slope * (x * x) * self.inv_two_knee
        }
    }
}

/// What a chunk asks for.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    /// No gain for any sample.
    Zero,
    /// The lowest gain for every sample.
    Floor,
    /// A gain for each sample.
    Each,
}

/// The largest and smallest detector value of a chunk. No value is NaN, so the
/// order does not matter: eight at a time do not wait for each other.
fn range(detected: &[f32]) -> (f32, f32) {
    const LANES: usize = 8;
    let mut max = [0.0f32; LANES];
    let mut min = [1e30f32; LANES];
    let (groups, rest) = detected.as_chunks::<LANES>();
    for group in groups {
        for lane in 0..LANES {
            max[lane] = max_or_second(max[lane], group[lane]);
            min[lane] = min_or_second(min[lane], group[lane]);
        }
    }
    let rest = rest.iter().copied();
    (
        max.into_iter().chain(rest.clone()).fold(0.0, max_or_second),
        min.into_iter().chain(rest).fold(1e30, min_or_second),
    )
}

/// The gain for each detector value, unless all of them get the same.
fn targets(detected: &[f32], gains: &mut [f32], params: &Params, curve: &Curve) -> Target {
    let (max, min) = range(detected);
    let values = gains.iter_mut().zip(detected);
    if params.is_upwcomp {
        if min > curve.above || max < curve.floor {
            return Target::Zero;
        }
        let floor = max_or_second(curve.floor, SUBNORMAL_FLOOR);
        for (gain, &value) in values {
            let clamped = min_or_second(max_or_second(value, floor), curve.above);
            *gain = curve.compress(curve.db(clamped), params);
        }
    } else if params.slope == 0.0 || min > curve.above {
        return Target::Zero;
    } else if max < curve.floor {
        return Target::Floor;
    } else if curve.floor >= 1e-24 {
        for (gain, &value) in values {
            let clamped = min_or_second(max_or_second(value, curve.floor), curve.above);
            *gain = curve.expand(curve.db(clamped), params);
        }
    } else {
        for (gain, &value) in values {
            *gain = if value > curve.above {
                0.0
            } else if value < SUBNORMAL_FLOOR {
                FLOOR_DB
            } else {
                curve.expand(curve.db(value), params)
            };
        }
    }
    Target::Each
}

/// A gain this close to 0 dB ends there when it decays, before it is
/// subnormal. Few samples come here, and out of line it does not slow
/// [`track`] down.
#[cold]
#[inline(never)]
fn flush(gain: f32, target: f32) -> f32 {
    if target == 0.0 { 0.0 } else { gain }
}

/// Attack while the gain asked for is above the last one, release otherwise.
///
/// Each sample waits for the one before it, so this loop takes most of the
/// filter's time. Both outcomes are ready before the comparison picks one:
/// picking the coefficients first makes that chain longer, and the loop almost
/// twice as slow.
#[inline(always)]
fn track(gains: &mut [f32], start: f32, params: &Params, limit: impl Fn(f32) -> f32) -> f32 {
    let Params {
        attack_gain,
        inv_attack_gain,
        release_gain,
        inv_release_gain,
        ..
    } = *params;
    let mut gain = start;
    for slot in gains {
        let target = *slot;
        let attacked = attack_gain * gain + inv_attack_gain * target;
        let released = release_gain * gain + inv_release_gain * target;
        let next = if target > gain { attacked } else { released };
        // The gain first: loud audio asks for 0 dB in most samples.
        gain = limit(if next.abs() < GAIN_ZERO_EPS {
            flush(next, target)
        } else {
            next
        });
        *slot = gain;
    }
    gain
}

/// Turn the gains asked for into the gains after attack and release, both in
/// dB, and return the last one.
fn follow(gains: &mut [f32], target: Target, prev_gain: f32, params: &Params) -> f32 {
    let mut gain = prev_gain;
    match (target, params.is_upwcomp) {
        (Target::Zero, false) => {
            for slot in gains {
                gain *= params.attack_gain;
                if gain > -GAIN_ZERO_EPS && gain < 0.0 {
                    gain = 0.0;
                }
                *slot = gain;
            }
        }
        (Target::Zero, true) => {
            for slot in gains {
                gain *= params.release_gain;
                if gain < GAIN_ZERO_EPS {
                    gain = 0.0;
                }
                *slot = gain;
            }
        }
        (Target::Floor, _) => {
            let step = params.inv_release_gain * FLOOR_DB;
            for slot in gains {
                gain = params.release_gain * gain + step;
                *slot = gain;
            }
        }
        (Target::Each, false) => gain = track(gains, gain, params, |gain| gain),
        (Target::Each, true) => {
            gain = track(gains, gain, params, |gain| max_or_second(gain, 0.0));
        }
    }
    gain
}

/// The fast path for one chunk. `false`, with nothing changed, when the power
/// overflows: the exact path has to do that chunk.
fn apply_fast(chunk: &mut [f32], params: &Params, curve: &Curve, channel: &mut Channel) -> bool {
    let mut detected = [0.0f32; CHUNK_FRAMES];
    let detected = &mut detected[..chunk.len()];
    let last = chunk.last().copied().unwrap_or(0.0);
    if params.detector == RMS_DETECT {
        let inv_rmscoef = 1.0 - params.rmscoef;
        let mut runave = channel.runave;
        let mut max = 0.0;
        for (slot, sample) in detected.iter_mut().zip(&*chunk) {
            runave = params.rmscoef * runave + inv_rmscoef * (sample * sample);
            if runave < SUBNORMAL_FLOOR {
                runave = 0.0;
            }
            *slot = runave;
            max = max_or_second(max, runave);
        }
        // NaN too: an infinite mean becomes NaN when the coefficient is 0.
        if max.is_nan() || max >= 1e30 {
            return false;
        }
        channel.runave = runave;
        channel.envelope = runave.sqrt();
    } else {
        for (slot, sample) in detected.iter_mut().zip(&*chunk) {
            *slot = sample.abs();
        }
        channel.runave = last * last;
        channel.envelope = last.abs();
    }

    let mut gains = [0.0f32; CHUNK_FRAMES];
    let gains = &mut gains[..chunk.len()];
    let target = targets(detected, gains, params, curve);
    if params.is_upwcomp {
        channel.gain_db = max_or_second(channel.gain_db, 0.0);
    }
    if target == Target::Zero && channel.gain_db == 0.0 {
        if params.output_gain != 1.0 {
            for sample in chunk {
                *sample *= params.output_gain;
            }
        }
        return true;
    }

    channel.gain_db = follow(gains, target, channel.gain_db, params);
    let output_gain = params.output_gain;
    if params.is_upwcomp {
        for (sample, &gain) in chunk.iter_mut().zip(&*gains) {
            *sample *= fast_exp2(gain * DB_TO_LOG2) * output_gain;
        }
    } else if target == Target::Floor && gains.first() == gains.last() {
        // The gain has settled.
        let gain = min_or_second(channel.gain_db, 0.0);
        let scale = fast_exp2(gain * DB_TO_LOG2) * output_gain;
        for sample in chunk {
            *sample *= scale;
        }
    } else {
        for (sample, &gain) in chunk.iter_mut().zip(&*gains) {
            *sample *= fast_exp2(min_or_second(gain, 0.0) * DB_TO_LOG2) * output_gain;
        }
    }
    true
}

/// Expand or compress one channel in place.
pub fn apply(plane: &mut [f32], params: &Params, state: State<'_>) {
    let curve = Curve::new(params);
    let mut channel = Channel {
        runave: *state.runave,
        envelope: *state.envelope,
        gain_db: *state.gain_db,
    };
    for chunk in plane.chunks_mut(CHUNK_FRAMES) {
        let mean_valid =
            params.detector != RMS_DETECT || (channel.runave.is_finite() && channel.runave >= 0.0);
        let state_valid = mean_valid && (FLOOR_DB..=60.0).contains(&channel.gain_db);
        let done = match &curve {
            Some(curve) if state_valid && all_finite(chunk) => {
                apply_fast(chunk, params, curve, &mut channel)
            }
            _ => false,
        };
        if !done {
            apply_exact(chunk, params, &mut channel);
        }
    }
    *state.runave = channel.runave;
    *state.envelope = channel.envelope;
    *state.gain_db = channel.gain_db;
}
