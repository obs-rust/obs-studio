#include "plugins/obs-filters/build/obs-filters-dsp-c-reference.pch.h"

/* The C backend's obs_filters_gain_apply: the loop gain_filter_audio ran
 * before the Rust port (#7368). */
void obs_filters_gain_apply(uint8_t *const *data, size_t channels, uint32_t frames, float multiple)
{
	if (multiple == 1.0f)
		return;

	for (size_t c = 0; c < channels; c++) {
		float *dst = (float *)data[c];
		if (dst) {
			for (size_t i = 0; i < frames; i++) {
				dst[i] *= multiple;
			}
		}
	}
}

/* The C backend's obs_filters_invert_polarity: the loop
 * invert_polarity_filter_audio ran before the Rust port (#7696). */
void obs_filters_invert_polarity(uint8_t *const *data, uint32_t frames)
{
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		float *channel_data = (float *)data[c];
		if (!channel_data)
			break;

		for (size_t i = 0; i < frames; i++)
			channel_data[i] *= -1.0f;
	}
}

/* The C backend's limiter and compressor, as limiter-filter.c.h ran it before
 * the Rust port (#7696). compressor-filter.c.h had a copy of its own. */
#define LIMITER_CHUNK_FRAMES 256u
#define LIMITER_SUBNORMAL_FLOOR 1e-20f

static inline float limiter_maxf(float a, float b)
{
	return a > b ? a : b;
}

float obs_filters_limiter_analyze(uint8_t *const *data, size_t channels, uint32_t frames, float attack_gain,
				  float release_gain, float *envelope, float *envelope_buf)
{
	if (frames == 0)
		return 0.0f;

	const float initial_env = *envelope;
	const bool params_finite = isfinite(initial_env) && initial_env >= 0.0f && isfinite(attack_gain) &&
				   isfinite(release_gain);
	float max_env = 0.0f;
	bool initialized = false;
	float chan_env[LIMITER_CHUNK_FRAMES];

	for (size_t chan = 0; chan < channels; ++chan) {
		const float *ch = (const float *)data[chan];
		if (!ch)
			continue;

		float env = initial_env;
		bool chan_finite = params_finite;
		float chan_max = 0.0f;

		for (uint32_t base = 0; base < frames; base += LIMITER_CHUNK_FRAMES) {
			uint32_t chunk = frames - base;
			if (chunk > LIMITER_CHUNK_FRAMES)
				chunk = LIMITER_CHUNK_FRAMES;
			const float *src = ch + base;
			float *dst = envelope_buf + base;

			if (chan_finite) {
				const float env_before = env;
				if (env < LIMITER_SUBNORMAL_FLOOR)
					env = 0.0f;

				if (!initialized) {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float env_in = fabsf(src[k]);
						const float g = (env < env_in) ? attack_gain : release_gain;
						env = env_in + g * (env - env_in);
						dst[k] = env;
						chan_max = limiter_maxf(chan_max, env);
					}
					if (isfinite(env)) {
						if (env < LIMITER_SUBNORMAL_FLOOR)
							env = 0.0f;
						continue;
					}
				} else {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float env_in = fabsf(src[k]);
						const float g = (env < env_in) ? attack_gain : release_gain;
						env = env_in + g * (env - env_in);
						chan_env[k] = env;
					}
					if (isfinite(env)) {
						for (uint32_t k = 0; k < chunk; ++k) {
							const float merged = limiter_maxf(dst[k], chan_env[k]);
							dst[k] = merged;
							chan_max = limiter_maxf(chan_max, merged);
						}
						if (env < LIMITER_SUBNORMAL_FLOOR)
							env = 0.0f;
						continue;
					}
				}

				/* Non-finite sample detected in this chunk: replay exact fmaxf path. */
				env = env_before;
				chan_finite = false;
			}

			if (!initialized)
				memset(dst, 0, chunk * sizeof(dst[0]));
			for (uint32_t k = 0; k < chunk; ++k) {
				const float env_in = fabsf(src[k]);
				if (env < env_in) {
					env = env_in + attack_gain * (env - env_in);
				} else {
					env = env_in + release_gain * (env - env_in);
				}
				const float merged = fmaxf(dst[k], env);
				dst[k] = merged;
				max_env = fmaxf(max_env, merged);
			}
		}

		max_env = fmaxf(max_env, chan_max);
		initialized = true;
	}

	if (!initialized)
		memset(envelope_buf, 0, frames * sizeof(envelope_buf[0]));

	float last_env = envelope_buf[frames - 1];
	if (isfinite(last_env) && last_env >= 0.0f && last_env < LIMITER_SUBNORMAL_FLOOR)
		last_env = 0.0f;
	*envelope = last_env;
	return max_env;
}

void obs_filters_limiter_compress(uint8_t *const *data, size_t channels, uint32_t frames, const float *envelope_buf,
				  float threshold, float slope, float output_gain)
{
	/* Below the threshold the gain is exactly db_to_mul(0) = 1; the margin
	 * leaves samples near it on the exact path (#3190). */
	const float below_threshold = db_to_mul(threshold) * 0.9999f;
	float gains[LIMITER_CHUNK_FRAMES];

	for (uint32_t base = 0; base < frames; base += LIMITER_CHUNK_FRAMES) {
		uint32_t chunk = frames - base;
		if (chunk > LIMITER_CHUNK_FRAMES)
			chunk = LIMITER_CHUNK_FRAMES;

		bool all_unity = (output_gain == 1.0f);
		float cached_env = -1.0f;
		float cached_gain = output_gain;
		const float *env_slice = envelope_buf + base;

		for (uint32_t k = 0; k < chunk; ++k) {
			const float env = env_slice[k];
			float total_gain;
			if (env < below_threshold) {
				total_gain = output_gain;
			} else if (env == cached_env) {
				total_gain = cached_gain;
				all_unity = false;
			} else {
				const float env_db = mul_to_db(env);
				float gain = slope * (threshold - env_db);
				gain = db_to_mul(fminf(0.0f, gain));
				total_gain = gain * output_gain;
				cached_env = env;
				cached_gain = total_gain;
				all_unity = false;
			}
			gains[k] = total_gain;
		}

		if (all_unity)
			continue;

		for (size_t c = 0; c < channels; ++c) {
			float *dst = (float *)data[c];
			if (!dst)
				continue;
			dst += base;
			for (uint32_t k = 0; k < chunk; ++k)
				dst[k] *= gains[k];
		}
	}
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef LIMITER_CHUNK_FRAMES
#undef LIMITER_SUBNORMAL_FLOOR

/* The C backend's obs_filters_noise_gate_apply: the loop
 * noise_gate_filter_audio ran before the Rust port (#7696). */
#define NOISE_GATE_CHUNK_FRAMES 256u
#define NOISE_GATE_MAX_FINITE 3.402823466e+38f

static inline float noise_gate_maxf(float a, float b)
{
	return a > b ? a : b;
}

static inline float noise_gate_minf(float a, float b)
{
	return a < b ? a : b;
}

static inline bool noise_gate_chunk_all_finite(const float *buf, uint32_t n)
{
	uint32_t max_abs = 0;
	for (uint32_t k = 0; k < n; ++k) {
		uint32_t bits;
		memcpy(&bits, &buf[k], sizeof(bits));
		bits &= 0x7fffffffu;
		if (bits > max_abs)
			max_abs = bits;
	}
	return max_abs < 0x7f800000u;
}

void obs_filters_noise_gate_apply(uint8_t *const *data, size_t channels, uint32_t frames,
				  const struct obs_filters_noise_gate_params *params,
				  struct obs_filters_noise_gate_state *state)
{
	const float close_threshold = params->close_threshold;
	const float open_threshold = params->open_threshold;
	const float sample_rate_i = params->sample_rate_i;
	const float release_rate = params->release_rate;
	const float attack_rate = params->attack_rate;
	const float decay_rate = params->decay_rate;
	const float hold_time = params->hold_time;
	if (channels == 0 || frames == 0)
		return;

	float *adata[MAX_AV_PLANES];
	for (size_t c = 0; c < channels; ++c)
		adata[c] = (float *)data[c];

	bool is_open = state->is_open;
	float attenuation = state->attenuation;
	float level = state->level;
	float held_time = state->held_time;

	const bool state_params_finite = isfinite(close_threshold) && isfinite(open_threshold) &&
					 isfinite(sample_rate_i) && isfinite(release_rate) && isfinite(attack_rate) &&
					 isfinite(decay_rate) && isfinite(hold_time);

	if (channels == 2 && state_params_finite && isfinite(attenuation) && isfinite(level) && isfinite(held_time)) {
		float *ch0 = adata[0];
		float *ch1 = adata[1];
		for (uint32_t i = 0; i < frames; ++i) {
			const float a0 = fabsf(ch0[i]);
			const float a1 = fabsf(ch1[i]);
			float cur_level;
			if (a0 <= NOISE_GATE_MAX_FINITE && a1 <= NOISE_GATE_MAX_FINITE) {
				cur_level = noise_gate_maxf(a0, a1);
				if (cur_level > open_threshold && !is_open)
					is_open = true;
				if (level < close_threshold && is_open) {
					held_time = 0.0f;
					is_open = false;
				}
				level = noise_gate_maxf(level, cur_level) - decay_rate;
				if (is_open) {
					attenuation = noise_gate_minf(1.0f, attenuation + attack_rate);
				} else {
					held_time += sample_rate_i;
					if (held_time > hold_time)
						attenuation = noise_gate_maxf(0.0f, attenuation - release_rate);
				}
			} else {
				cur_level = fmaxf(a0, a1);
				if (cur_level > open_threshold && !is_open)
					is_open = true;
				if (level < close_threshold && is_open) {
					held_time = 0.0f;
					is_open = false;
				}
				level = fmaxf(level, cur_level) - decay_rate;
				if (is_open) {
					attenuation = fminf(1.0f, attenuation + attack_rate);
				} else {
					held_time += sample_rate_i;
					if (held_time > hold_time)
						attenuation = fmaxf(0.0f, attenuation - release_rate);
				}
			}
			if (attenuation != 1.0f) {
				ch0[i] *= attenuation;
				ch1[i] *= attenuation;
			}
		}

		state->is_open = is_open;
		state->attenuation = attenuation;
		state->level = level;
		state->held_time = held_time;
		return;
	}

	float peak[NOISE_GATE_CHUNK_FRAMES];
	float att[NOISE_GATE_CHUNK_FRAMES];

	for (uint32_t base = 0; base < frames; base += NOISE_GATE_CHUNK_FRAMES) {
		uint32_t chunk = frames - base;
		if (chunk > NOISE_GATE_CHUNK_FRAMES)
			chunk = NOISE_GATE_CHUNK_FRAMES;

		bool finite_chunk = state_params_finite && isfinite(attenuation) && isfinite(level) &&
				    isfinite(held_time);
		for (size_t c = 0; c < channels && finite_chunk; ++c) {
			if (!noise_gate_chunk_all_finite(adata[c] + base, chunk))
				finite_chunk = false;
		}

		if (finite_chunk) {
			const float *ch0 = adata[0] + base;
			for (uint32_t k = 0; k < chunk; ++k)
				peak[k] = fabsf(ch0[k]);
			for (size_t j = 1; j < channels; j++) {
				const float *chj = adata[j] + base;
				for (uint32_t k = 0; k < chunk; ++k)
					peak[k] = noise_gate_maxf(peak[k], fabsf(chj[k]));
			}

			bool all_one = true;
			bool all_zero = true;
			for (uint32_t k = 0; k < chunk; ++k) {
				const float cur_level = peak[k];

				if (cur_level > open_threshold && !is_open)
					is_open = true;
				if (level < close_threshold && is_open) {
					held_time = 0.0f;
					is_open = false;
				}

				level = noise_gate_maxf(level, cur_level) - decay_rate;

				if (is_open) {
					attenuation = noise_gate_minf(1.0f, attenuation + attack_rate);
				} else {
					held_time += sample_rate_i;
					if (held_time > hold_time)
						attenuation = noise_gate_maxf(0.0f, attenuation - release_rate);
				}

				att[k] = attenuation;
				if (attenuation != 1.0f)
					all_one = false;
				if (attenuation != 0.0f)
					all_zero = false;
			}

			if (!all_one) {
				if (all_zero) {
					for (size_t c = 0; c < channels; ++c) {
						float *dst = adata[c] + base;
						for (uint32_t k = 0; k < chunk; ++k)
							dst[k] *= 0.0f;
					}
				} else {
					for (size_t c = 0; c < channels; ++c) {
						float *dst = adata[c] + base;
						for (uint32_t k = 0; k < chunk; ++k)
							dst[k] *= att[k];
					}
				}
			}
			continue;
		}

		for (uint32_t k = 0; k < chunk; ++k) {
			const size_t i = (size_t)(base + k);
			float cur_level = fabsf(adata[0][i]);
			for (size_t j = 1; j < channels; j++)
				cur_level = fmaxf(cur_level, fabsf(adata[j][i]));

			if (cur_level > open_threshold && !is_open)
				is_open = true;
			if (level < close_threshold && is_open) {
				held_time = 0.0f;
				is_open = false;
			}

			level = fmaxf(level, cur_level) - decay_rate;

			if (is_open) {
				attenuation = fminf(1.0f, attenuation + attack_rate);
			} else {
				held_time += sample_rate_i;
				if (held_time > hold_time)
					attenuation = fmaxf(0.0f, attenuation - release_rate);
			}

			if (attenuation != 1.0f) {
				for (size_t c = 0; c < channels; ++c)
					adata[c][i] *= attenuation;
			}
		}
	}

	state->is_open = is_open;
	state->attenuation = attenuation;
	state->level = level;
	state->held_time = held_time;
}

#undef NOISE_GATE_CHUNK_FRAMES
#undef NOISE_GATE_MAX_FINITE

/* The C backend's expander and upward compressor: the loop
 * expander_filter_audio ran before the Rust port (#7696), and the gain stage of
 * one sample. */
#define EXPANDER_CHUNK_FRAMES 256u
#define EXPANDER_RMS_DETECT 0
#define EXPANDER_PEAK_DETECT 2
#define EXPANDER_SUBNORMAL_FLOOR 1e-30f
#define EXPANDER_GAIN_ZERO_EPS 1e-12f

static inline float expander_maxf(float a, float b)
{
	return a > b ? a : b;
}

static inline float expander_minf(float a, float b)
{
	return a < b ? a : b;
}

static inline bool expander_chunk_all_finite(const float *buf, uint32_t n)
{
	uint32_t max_abs = 0;
	for (uint32_t k = 0; k < n; ++k) {
		uint32_t bits;
		memcpy(&bits, &buf[k], sizeof(bits));
		bits &= 0x7fffffffu;
		if (bits > max_abs)
			max_abs = bits;
	}
	return max_abs < 0x7f800000u;
}

/* Zero-division, branchless IEEE-754 log2f for positive normal x.
 * Remaps mantissa to [sqrt(0.5), sqrt(2)) and evaluates a degree-6 minimax
 * polynomial in f = m - 1. Max error: 6.29e-7 (< 3.8e-6 dB). */
static inline float expander_fast_log2f(float x)
{
	uint32_t bits;
	memcpy(&bits, &x, sizeof(bits));
	const uint32_t adj = bits + (0x3f800000u - 0x3f3504f3u);
	const int32_t e = (int32_t)(adj >> 23) - 127;
	const uint32_t mbits = (adj & 0x007fffffu) + 0x3f3504f3u;
	float m;
	memcpy(&m, &mbits, sizeof(m));
	const float f = m - 1.0f;
	float p = 0.168186591f;
	p = p * f - 0.267963871f;
	p = p * f + 0.296119557f;
	p = p * f - 0.359524455f;
	p = p * f + 0.480613125f;
	p = p * f - 0.721360179f;
	p = p * f + 1.44269652f;
	return (float)e + f * p;
}

/* Branchless IEEE-754 exp2f for x in [-126, 126].
 * Returns exact 1.0f at x == 0.0f. Max rel error: 2.14e-7 (< 1.9e-6 dB). */
static inline float expander_fast_exp2f(float x)
{
	const float xs = x + 126.0f;
	const int32_t ei = (int32_t)xs;
	const float f = xs - (float)ei;
	float p = 0.00178836874f;
	p = p * f + 0.0091993876f;
	p = p * f + 0.0556570544f;
	p = p * f + 0.240207194f;
	p = p * f + 0.693147568f;
	const float y = 1.0f + f * p;
	const uint32_t ebits = (uint32_t)(ei + 1) << 23;
	float scale;
	memcpy(&scale, &ebits, sizeof(scale));
	return y * scale;
}

static inline void expander_process_sample(size_t idx, float *samples, float *env_buf, float *gain_db, bool is_upwcomp,
					   float channel_gain, float threshold, float slope, float attack_gain,
					   float inv_attack_gain, float release_gain, float inv_release_gain,
					   float output_gain, float knee)
{
	/* --------------------------------- */
	/* gain stage of expansion           */

	float env_db = mul_to_db(env_buf[idx]);
	float diff = threshold - env_db;

	if (is_upwcomp && env_db <= (threshold - 60.0f) / 2.0f)
		diff = env_db + 60.0f > 0.0f ? env_db + 60.0f : 0.0f;

	float gain = 0.0f;
	float prev_gain = 0.0f;
	// Note that the gain is always >= 0 for the upward compressor
	// but is always <=0 for the expander.
	if (is_upwcomp) {
		prev_gain = idx > 0 ? fmaxf(gain_db[idx - 1], 0.0f) : fmaxf(channel_gain, 0.0f);
		// gain above knee (included for clarity):
		if (env_db >= threshold + knee / 2.0f)
			gain = 0.0f;
		// gain below knee:
		if (threshold - knee / 2.0f >= env_db)
			gain = slope * diff;
		// gain in knee:
		if (env_db > threshold - knee / 2.0f && threshold + knee / 2.0f > env_db) {
			const float x = diff + knee / 2.0f;
			gain = slope * (x * x) / (2.0f * knee);
		}
	} else {
		prev_gain = idx > 0 ? gain_db[idx - 1] : channel_gain;
		/* A unity ratio has zero gain even when silence makes diff infinite. */
		gain = slope != 0.0f && diff > 0.0f ? fmaxf(slope * diff, -60.0f) : 0.0f;
	}

	/* --------------------------------- */
	/* ballistics (attack/release)       */

	if (gain > prev_gain)
		gain_db[idx] = attack_gain * prev_gain + inv_attack_gain * gain;
	else
		gain_db[idx] = release_gain * prev_gain + inv_release_gain * gain;

	/* --------------------------------- */
	/* output                            */

	if (!is_upwcomp) {
		/* fminf(0, x) is 0 unless x < 0, and db_to_mul(0) is exactly 1. */
		gain = gain_db[idx] < 0.0f ? db_to_mul(gain_db[idx]) : 1.0f;
	} else {
		gain = gain_db[idx] == 0.0f ? 1.0f : db_to_mul(gain_db[idx]);
	}

	samples[idx] *= gain * output_gain;
}

static void expander_process_chunk_exact(float *dst, uint32_t chunk, int detector, bool is_upwcomp, float rmscoef,
					 float inv_rmscoef, float threshold, float slope, float attack_gain,
					 float inv_attack_gain, float release_gain, float inv_release_gain,
					 float output_gain, float knee, float *runave_io, float *env_last_io,
					 float *gain_db_io)
{
	float env_buf[EXPANDER_CHUNK_FRAMES];
	float gain_buf[EXPANDER_CHUNK_FRAMES];
	float ra = *runave_io;

	if (detector == EXPANDER_RMS_DETECT) {
		const float s0 = dst[0];
		ra = rmscoef * ra + inv_rmscoef * (s0 * s0);
		env_buf[0] = fmaxf(0.0f, sqrtf(fmaxf(ra, 0.0f)));
		for (uint32_t k = 1; k < chunk; ++k) {
			const float s = dst[k];
			ra = rmscoef * ra + inv_rmscoef * (s * s);
			env_buf[k] = fmaxf(0.0f, sqrtf(ra));
		}
		*runave_io = ra;
	} else if (detector == EXPANDER_PEAK_DETECT) {
		for (uint32_t k = 0; k < chunk; ++k)
			env_buf[k] = fmaxf(0.0f, fabsf(dst[k]));
		const float last = dst[chunk - 1];
		*runave_io = last * last;
	} else {
		memset(env_buf, 0, chunk * sizeof(float));
		*runave_io = 0.0f;
	}
	*env_last_io = env_buf[chunk - 1];

	const float channel_gain = *gain_db_io;
	for (uint32_t k = 0; k < chunk; ++k) {
		expander_process_sample(k, dst, env_buf, gain_buf, is_upwcomp, channel_gain, threshold, slope,
					attack_gain, inv_attack_gain, release_gain, inv_release_gain, output_gain,
					knee);
	}
	*gain_db_io = gain_buf[chunk - 1];
}

void obs_filters_expander_apply(uint8_t *const *data, size_t channels, uint32_t frames,
				const struct obs_filters_expander_params *params, float *runave, float *envelope,
				float *gain_db)
{
	const uint32_t num_samples = frames;
	if (num_samples == 0)
		return;

	const float rmscoef = params->rmscoef;
	const float inv_rmscoef = 1.0f - rmscoef;
	const float attack_gain = params->attack_gain;
	const float release_gain = params->release_gain;
	const float inv_attack_gain = params->inv_attack_gain;
	const float inv_release_gain = params->inv_release_gain;
	const float threshold = params->threshold;
	const float slope = params->slope;
	const float output_gain = params->output_gain;
	const bool is_upwcomp = params->is_upwcomp;
	const float knee = params->knee;
	const int detector = params->detector;
	const bool is_rms = (detector == EXPANDER_RMS_DETECT);
	const bool is_peak = (detector == EXPANDER_PEAK_DETECT);

	/* 20 * log10(2) for peak amplitude; 10 * log10(2) for RMS squared power
	 * (avoids per-sample sqrtf since 20*log10(sqrt(p)) == 10*log10(p)). */
	const float log2_to_db = is_rms ? 3.010299956639812f : 6.020599913279624f;
	const float db_to_log2 = 0.16609640474436812f;

	const bool params_valid =
		(is_rms || is_peak) && isfinite(rmscoef) && rmscoef >= 0.0f && rmscoef <= 1.0f &&
		isfinite(attack_gain) && attack_gain >= 0.0f && attack_gain <= 1.0f && isfinite(release_gain) &&
		release_gain >= 0.0f && release_gain <= 1.0f && isfinite(output_gain) && threshold >= -60.0f &&
		threshold <= 0.0f &&
		(is_upwcomp ? (knee >= 0.0f && slope >= 0.0f && slope <= 1.0f) : (slope <= 0.0f && slope >= -20.0f));

	float above_lin = 0.0f;
	float floor_lin = 0.0f;
	float half_knee = 0.0f;
	float hi_knee = 0.0f;
	float lo_knee = 0.0f;
	float mid_floor = 0.0f;
	float inv_two_knee = 0.0f;

	if (params_valid) {
		if (!is_upwcomp) {
			above_lin = db_to_mul(threshold) * 1.0001f;
			floor_lin = slope < 0.0f ? db_to_mul(threshold + 60.0f / slope) * 0.9999f : 0.0f;
		} else {
			half_knee = knee * 0.5f;
			hi_knee = threshold + half_knee;
			lo_knee = threshold - half_knee;
			mid_floor = (threshold - 60.0f) * 0.5f;
			inv_two_knee = knee > 0.0f ? 1.0f / (2.0f * knee) : 0.0f;
			above_lin = db_to_mul(hi_knee) * 1.0001f;
			const float floor_db = expander_minf(-60.0f, lo_knee);
			floor_lin = db_to_mul(floor_db) * 0.9999f;
		}
		if (is_rms) {
			above_lin *= above_lin;
			floor_lin *= floor_lin;
		}
	}

	float det_buf[EXPANDER_CHUNK_FRAMES];
	float target_buf[EXPANDER_CHUNK_FRAMES];
	float gain_buf[EXPANDER_CHUNK_FRAMES];

	for (size_t chan = 0; chan < channels; ++chan) {
		float *ch = (float *)data[chan];
		if (!ch)
			continue;

		float ra = runave[chan];
		float env_last = envelope[chan];
		float prev_gain = gain_db[chan];

		for (uint32_t base = 0; base < num_samples; base += EXPANDER_CHUNK_FRAMES) {
			uint32_t chunk = num_samples - base;
			if (chunk > EXPANDER_CHUNK_FRAMES)
				chunk = EXPANDER_CHUNK_FRAMES;
			float *dst = ch + base;

			const bool state_ok = params_valid && (!is_rms || (isfinite(ra) && ra >= 0.0f)) &&
					      isfinite(prev_gain) && prev_gain >= -60.0f && prev_gain <= 60.0f &&
					      expander_chunk_all_finite(dst, chunk);

			if (!state_ok) {
				expander_process_chunk_exact(dst, chunk, detector, is_upwcomp, rmscoef, inv_rmscoef,
							     threshold, slope, attack_gain, inv_attack_gain,
							     release_gain, inv_release_gain, output_gain, knee, &ra,
							     &env_last, &prev_gain);
				continue;
			}

			/* Stage 1: L1-local envelope detection (no per-sample sqrtf in RMS) */
			float max_det = 0.0f;
			float min_det = 1e30f;
			if (is_rms) {
				const float ra_before_chunk = ra;
				for (uint32_t k = 0; k < chunk; ++k) {
					const float s = dst[k];
					ra = rmscoef * ra + inv_rmscoef * (s * s);
					if (ra < EXPANDER_SUBNORMAL_FLOOR)
						ra = 0.0f;
					det_buf[k] = ra;
					max_det = expander_maxf(max_det, ra);
					min_det = expander_minf(min_det, ra);
				}
				if (!(max_det < 1e30f)) {
					/* Input squared overflowed to Inf: redo chunk via exact path */
					ra = ra_before_chunk;
					expander_process_chunk_exact(dst, chunk, detector, is_upwcomp, rmscoef,
								     inv_rmscoef, threshold, slope, attack_gain,
								     inv_attack_gain, release_gain, inv_release_gain,
								     output_gain, knee, &ra, &env_last, &prev_gain);
					continue;
				}
				env_last = sqrtf(ra);
			} else {
				for (uint32_t k = 0; k < chunk; ++k) {
					const float a = fabsf(dst[k]);
					det_buf[k] = a;
					max_det = expander_maxf(max_det, a);
					min_det = expander_minf(min_det, a);
				}
				const float last = dst[chunk - 1];
				ra = last * last;
				env_last = det_buf[chunk - 1];
			}

			/* Stage 2: Target gain in dB (linear-domain skips + zero-div log2) */
			bool all_zero_target = false;
			bool all_floor_target = false;
			if (!is_upwcomp) {
				if (slope == 0.0f || min_det > above_lin) {
					all_zero_target = true;
				} else if (slope < 0.0f && max_det < floor_lin) {
					all_floor_target = true;
				} else if (floor_lin >= 1e-24f) {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float dc =
							expander_minf(expander_maxf(det_buf[k], floor_lin), above_lin);
						const float env_db = expander_fast_log2f(dc) * log2_to_db;
						const float diff = expander_maxf(threshold - env_db, 0.0f);
						target_buf[k] = expander_maxf(slope * diff, -60.0f);
					}
				} else {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float d = det_buf[k];
						if (d > above_lin) {
							target_buf[k] = 0.0f;
						} else if (d < EXPANDER_SUBNORMAL_FLOOR) {
							target_buf[k] = -60.0f;
						} else {
							const float env_db = expander_fast_log2f(d) * log2_to_db;
							const float diff = expander_maxf(threshold - env_db, 0.0f);
							target_buf[k] = expander_maxf(slope * diff, -60.0f);
						}
					}
				}
			} else {
				prev_gain = expander_maxf(prev_gain, 0.0f);
				if (min_det > above_lin || max_det < floor_lin) {
					all_zero_target = true;
				} else {
					const float safe_floor = expander_maxf(floor_lin, EXPANDER_SUBNORMAL_FLOOR);
					for (uint32_t k = 0; k < chunk; ++k) {
						const float dc =
							expander_minf(expander_maxf(det_buf[k], safe_floor), above_lin);
						const float env_db = expander_fast_log2f(dc) * log2_to_db;
						float diff = threshold - env_db;
						if (env_db <= mid_floor)
							diff = expander_maxf(env_db + 60.0f, 0.0f);
						float target;
						if (env_db >= hi_knee) {
							target = 0.0f;
						} else if (lo_knee >= env_db) {
							target = slope * diff;
						} else {
							const float x = diff + half_knee;
							target = slope * (x * x) * inv_two_knee;
						}
						target_buf[k] = target;
					}
				}
			}

			/* Stage 3: Ballistics + linear gain apply */
			if (all_zero_target && prev_gain == 0.0f) {
				if (output_gain != 1.0f) {
					for (uint32_t k = 0; k < chunk; ++k)
						dst[k] *= output_gain;
				}
				continue;
			}

			if (!is_upwcomp) {
				if (all_zero_target) {
					for (uint32_t k = 0; k < chunk; ++k) {
						prev_gain = attack_gain * prev_gain;
						if (prev_gain > -EXPANDER_GAIN_ZERO_EPS && prev_gain < 0.0f)
							prev_gain = 0.0f;
						gain_buf[k] = prev_gain;
					}
				} else if (all_floor_target) {
					const float c_target = inv_release_gain * -60.0f;
					for (uint32_t k = 0; k < chunk; ++k) {
						prev_gain = release_gain * prev_gain + c_target;
						gain_buf[k] = prev_gain;
					}
				} else {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float target = target_buf[k];
						const bool atk = target > prev_gain;
						const float c = atk ? attack_gain : release_gain;
						const float ic = atk ? inv_attack_gain : inv_release_gain;
						prev_gain = c * prev_gain + ic * target;
						if (target == 0.0f && prev_gain > -EXPANDER_GAIN_ZERO_EPS &&
						    prev_gain < 0.0f)
							prev_gain = 0.0f;
						gain_buf[k] = prev_gain;
					}
				}

				if (all_floor_target && gain_buf[0] == gain_buf[chunk - 1]) {
					const float g = expander_fast_exp2f(gain_buf[0] * db_to_log2) * output_gain;
					for (uint32_t k = 0; k < chunk; ++k)
						dst[k] *= g;
				} else {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float g = expander_fast_exp2f(expander_minf(gain_buf[k], 0.0f) *
										    db_to_log2);
						dst[k] *= g * output_gain;
					}
				}
			} else {
				if (all_zero_target) {
					for (uint32_t k = 0; k < chunk; ++k) {
						prev_gain = release_gain * prev_gain;
						if (prev_gain < EXPANDER_GAIN_ZERO_EPS)
							prev_gain = 0.0f;
						gain_buf[k] = prev_gain;
					}
				} else {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float target = target_buf[k];
						const bool atk = target > prev_gain;
						const float c = atk ? attack_gain : release_gain;
						const float ic = atk ? inv_attack_gain : inv_release_gain;
						float cur = c * prev_gain + ic * target;
						if (target == 0.0f && cur < EXPANDER_GAIN_ZERO_EPS)
							cur = 0.0f;
						prev_gain = expander_maxf(cur, 0.0f);
						gain_buf[k] = prev_gain;
					}
				}
				for (uint32_t k = 0; k < chunk; ++k) {
					const float g = expander_fast_exp2f(gain_buf[k] * db_to_log2);
					dst[k] *= g * output_gain;
				}
			}
		}

		runave[chan] = ra;
		envelope[chan] = env_last;
		gain_db[chan] = prev_gain;
	}
}

float obs_filters_expander_sample(float *sample, float envelope, float prev_gain,
				  const struct obs_filters_expander_params *params)
{
	float gain_db;
	expander_process_sample(0, sample, &envelope, &gain_db, params->is_upwcomp, prev_gain, params->threshold,
				params->slope, params->attack_gain, params->inv_attack_gain, params->release_gain,
				params->inv_release_gain, params->output_gain, params->knee);
	return gain_db;
}

#undef EXPANDER_CHUNK_FRAMES
#undef EXPANDER_RMS_DETECT
#undef EXPANDER_PEAK_DETECT
#undef EXPANDER_SUBNORMAL_FLOOR
#undef EXPANDER_GAIN_ZERO_EPS

/* The C backend's sample loops of the noise suppression: what
 * noise-suppress-filter.c.h ran before the Rust port (#7696). */
void obs_filters_noise_suppress_to_i16(const float *src, int16_t *dst, size_t frames)
{
	for (size_t j = 0; j < frames; j++) {
		float s = src[j];
		if (s > 1.0f)
			s = 1.0f;
		else if (s < -1.0f)
			s = -1.0f;
		dst[j] = (int16_t)(s * (float)INT16_MAX);
	}
}

void obs_filters_noise_suppress_from_i16(const int16_t *src, float *dst, size_t frames)
{
	for (size_t j = 0; j < frames; j++)
		dst[j] = (float)src[j] / ((float)INT16_MAX + 1.0f);
}

void obs_filters_noise_suppress_copy_last(const float *src, size_t src_frames, float *dst, size_t dst_frames,
					  float scale)
{
	for (ptrdiff_t j = 0, k = (ptrdiff_t)src_frames - (ptrdiff_t)dst_frames; j < (ptrdiff_t)dst_frames; ++j, ++k)
		dst[j] = k >= 0 ? src[k] * scale : 0.0f;
}
