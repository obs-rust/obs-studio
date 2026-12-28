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
