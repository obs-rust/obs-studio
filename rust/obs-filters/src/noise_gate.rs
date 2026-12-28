//! The noise gate's sample loop (`noise_gate_filter_audio` in
//! `plugins/obs-filters/noise-gate-filter.c.h`).

/// The settings, as `noise_gate_update` derives them. Thresholds are linear,
/// rates are per frame, times are in seconds.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub open_threshold: f32,
    pub close_threshold: f32,
    pub decay_rate: f32,
    pub attack_rate: f32,
    pub release_rate: f32,
    pub hold_time: f32,
    pub sample_rate_i: f32,
}

/// What the gate carries from one buffer to the next.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub is_open: bool,
    pub attenuation: f32,
    pub level: f32,
    pub held_time: f32,
}

/// `NOISE_GATE_CHUNK_FRAMES`.
const CHUNK_FRAMES: usize = 256;

/// `noise_gate_maxf`: `b` when either is NaN, unlike [`f32::max`]. On finite
/// values it is the same, and it vectorizes.
fn max_or_second(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// `noise_gate_minf`.
fn min_or_second(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

impl Params {
    fn is_finite(&self) -> bool {
        [
            self.open_threshold,
            self.close_threshold,
            self.decay_rate,
            self.attack_rate,
            self.release_rate,
            self.hold_time,
            self.sample_rate_i,
        ]
        .iter()
        .all(|value| value.is_finite())
    }
}

impl State {
    fn is_finite(&self) -> bool {
        self.attenuation.is_finite() && self.level.is_finite() && self.held_time.is_finite()
    }

    /// One frame with the input level `current`: the new attenuation.
    #[inline(always)]
    fn step(
        &mut self,
        params: &Params,
        current: f32,
        max: impl Fn(f32, f32) -> f32,
        min: impl Fn(f32, f32) -> f32,
    ) -> f32 {
        if current > params.open_threshold && !self.is_open {
            self.is_open = true;
        }
        // The level before this frame: a gate that opens on a level still
        // below the close threshold closes again at once.
        if self.level < params.close_threshold && self.is_open {
            self.held_time = 0.0;
            self.is_open = false;
        }

        self.level = max(self.level, current) - params.decay_rate;

        if self.is_open {
            self.attenuation = min(1.0, self.attenuation + params.attack_rate);
        } else {
            self.held_time += params.sample_rate_i;
            if self.held_time > params.hold_time {
                self.attenuation = max(0.0, self.attenuation - params.release_rate);
            }
        }
        self.attenuation
    }
}

/// Open and close the gate by the loudest plane of each frame, and scale
/// every plane by its attenuation. A missing plane (`None`, a NULL pointer in
/// C, which the C follows) is skipped; without any plane nothing changes.
///
/// The C has a third path, for two channels. All of them give the same
/// samples and state, so there are two here: one for finite chunks, and one
/// that ignores NaN in the maximum.
pub fn apply(planes: &mut [Option<&mut [f32]>], params: &Params, state: &mut State) {
    let frames = planes.iter().flatten().map(|plane| plane.len()).min();
    let params_finite = params.is_finite();
    let mut gain = [0.0f32; CHUNK_FRAMES];

    for base in (0..frames.unwrap_or(0)).step_by(CHUNK_FRAMES) {
        let end = frames.unwrap_or(0).min(base + CHUNK_FRAMES);
        let gain = &mut gain[..end - base];

        let finite = params_finite
            && state.is_finite()
            && planes
                .iter()
                .flatten()
                .all(|plane| all_finite(&plane[base..end]));
        gain.fill(0.0);
        if finite {
            for plane in planes.iter().flatten() {
                for (peak, sample) in gain.iter_mut().zip(&plane[base..end]) {
                    *peak = max_or_second(*peak, sample.abs());
                }
            }
            for value in gain.iter_mut() {
                *value = state.step(params, *value, max_or_second, min_or_second);
            }
        } else {
            // From the first plane, not from 0: a frame that is NaN in every
            // plane has a NaN peak, and `step` then ignores the peak.
            let mut present = planes.iter().flatten();
            if let Some(first) = present.next() {
                for (peak, sample) in gain.iter_mut().zip(&first[base..end]) {
                    *peak = sample.abs();
                }
            }
            for plane in present {
                for (peak, sample) in gain.iter_mut().zip(&plane[base..end]) {
                    *peak = peak.max(sample.abs());
                }
            }
            for value in gain.iter_mut() {
                *value = state.step(params, *value, f32::max, f32::min);
            }
        }

        if gain.iter().all(|&value| value == 1.0) {
            continue;
        }
        for plane in planes.iter_mut().flatten() {
            for (sample, &gain) in plane[base..end].iter_mut().zip(gain.iter()) {
                *sample *= gain;
            }
        }
    }
}

/// `noise_gate_chunk_all_finite`: without a branch per sample, so it
/// vectorizes.
fn all_finite(samples: &[f32]) -> bool {
    let largest = samples.iter().fold(0, |largest: u32, sample| {
        largest.max(sample.abs().to_bits())
    });
    largest < f32::INFINITY.to_bits()
}
