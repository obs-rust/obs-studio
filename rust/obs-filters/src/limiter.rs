//! The limiter's two steps (`limiter_analyze_envelope` and
//! `limiter_process_compression` in `plugins/obs-filters/limiter-filter.c.h`):
//! [`analyze`] follows the loudest channel, [`compress`] turns the envelope
//! into a gain and applies it. The compressor
//! (`compressor_analyze_channels` and `process_compression` in
//! `compressor-filter.c.h`) runs the same two steps with a lower slope.
//!
//! The envelope buffer belongs to the C, which grows it before the call. The
//! arithmetic is the C's, operation for operation and in the same order.

/// `LIMITER_CHUNK_FRAMES`.
const CHUNK_FRAMES: usize = 256;
/// `LIMITER_SUBNORMAL_FLOOR`: an envelope below this is silence. It keeps
/// the decay out of the slow subnormal range.
const SUBNORMAL_FLOOR: f32 = 1e-20;

/// `mul_to_db` in `libobs/media-io/audio-math.h`.
fn mul_to_db(mul: f32) -> f32 {
    if mul == 0.0 {
        f32::NEG_INFINITY
    } else {
        20.0 * mul.log10()
    }
}

/// `db_to_mul` in `libobs/media-io/audio-math.h`.
fn db_to_mul(db: f32) -> f32 {
    if db.is_finite() {
        10.0f32.powf(db / 20.0)
    } else {
        0.0
    }
}

/// `limiter_maxf`: `b` when either is NaN, unlike [`f32::max`].
fn max_or_second(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// One sample of the envelope: attack while the input is louder, release
/// otherwise.
fn follow(env: f32, sample: f32, attack_gain: f32, release_gain: f32) -> f32 {
    let env_in = sample.abs();
    let gain = if env < env_in {
        attack_gain
    } else {
        release_gain
    };
    env_in + gain * (env - env_in)
}

fn flush(env: f32) -> f32 {
    if env < SUBNORMAL_FLOOR { 0.0 } else { env }
}

/// Write the envelope of the loudest channel to `envelope_buf`, one value per
/// frame, and return its maximum. `envelope` is the state between buffers.
///
/// Every channel starts from the same state. A missing plane (`None`, a NULL
/// pointer in C) is skipped; with no plane at all the envelope is 0. A chunk
/// in which the envelope stops being finite is done again on the C's slow
/// path, which ignores NaN in the maximum, and so are the chunks after it.
pub fn analyze(
    planes: &[Option<&[f32]>],
    attack_gain: f32,
    release_gain: f32,
    envelope: &mut f32,
    envelope_buf: &mut [f32],
) -> f32 {
    let initial_env = *envelope;
    let params_finite = initial_env.is_finite()
        && initial_env >= 0.0
        && attack_gain.is_finite()
        && release_gain.is_finite();
    let mut max_env = 0.0f32;
    let mut initialized = false;
    let mut chan_env = [0.0f32; CHUNK_FRAMES];

    for plane in planes.iter().flatten() {
        let mut env = initial_env;
        let mut chan_finite = params_finite;
        let mut chan_max = 0.0f32;

        for (src, dst) in plane
            .chunks(CHUNK_FRAMES)
            .zip(envelope_buf.chunks_mut(CHUNK_FRAMES))
        {
            if chan_finite {
                let env_before = env;
                env = flush(env);
                if initialized {
                    for (out, &sample) in chan_env.iter_mut().zip(src) {
                        env = follow(env, sample, attack_gain, release_gain);
                        *out = env;
                    }
                    if env.is_finite() {
                        for (out, &value) in dst.iter_mut().zip(&chan_env) {
                            *out = max_or_second(*out, value);
                            chan_max = max_or_second(chan_max, *out);
                        }
                        env = flush(env);
                        continue;
                    }
                } else {
                    for (out, &sample) in dst.iter_mut().zip(src) {
                        env = follow(env, sample, attack_gain, release_gain);
                        *out = env;
                        chan_max = max_or_second(chan_max, env);
                    }
                    if env.is_finite() {
                        env = flush(env);
                        continue;
                    }
                }
                env = env_before;
                chan_finite = false;
            }

            if !initialized {
                dst.fill(0.0);
            }
            for (out, &sample) in dst.iter_mut().zip(src) {
                env = follow(env, sample, attack_gain, release_gain);
                *out = out.max(env);
                max_env = max_env.max(*out);
            }
        }

        max_env = max_env.max(chan_max);
        initialized = true;
    }

    if !initialized {
        envelope_buf.fill(0.0);
    }
    if let Some(&last) = envelope_buf.last() {
        *envelope = if last.is_finite() && last >= 0.0 {
            flush(last)
        } else {
            last
        };
    }
    max_env
}

/// Scale every present plane by the gain the envelope asks for.
///
/// Below the threshold the gain is exactly the output gain; the margin
/// leaves values near it on the exact path (#3190). A chunk whose gains are
/// all 1 is not touched. With a slope of 0 (a compressor ratio of 1) every gain
/// is the output gain.
pub fn compress(
    planes: &mut [Option<&mut [f32]>],
    envelope_buf: &[f32],
    threshold: f32,
    slope: f32,
    output_gain: f32,
) {
    let below_threshold = if slope == 0.0 {
        f32::INFINITY
    } else {
        db_to_mul(threshold) * 0.9999
    };
    let mut gains = [0.0f32; CHUNK_FRAMES];

    for (chunk, envelopes) in envelope_buf.chunks(CHUNK_FRAMES).enumerate() {
        #[allow(clippy::float_cmp, reason = "the C skips exactly 1.0f")]
        let mut all_unity = output_gain == 1.0;
        let mut cached_env = -1.0f32;
        let mut cached_gain = output_gain;

        for (gain, &env) in gains.iter_mut().zip(envelopes) {
            #[allow(
                clippy::float_cmp,
                reason = "the C reuses the gain of an equal envelope"
            )]
            let same = env == cached_env;
            *gain = if env < below_threshold {
                output_gain
            } else {
                all_unity = false;
                if !same {
                    let reduction = slope * (threshold - mul_to_db(env));
                    cached_env = env;
                    cached_gain = db_to_mul(0.0f32.min(reduction)) * output_gain;
                }
                cached_gain
            };
        }
        if all_unity {
            continue;
        }
        let start = chunk * CHUNK_FRAMES;
        for plane in planes.iter_mut().flatten() {
            for (sample, &gain) in plane.iter_mut().skip(start).zip(&gains[..envelopes.len()]) {
                *sample *= gain;
            }
        }
    }
}
