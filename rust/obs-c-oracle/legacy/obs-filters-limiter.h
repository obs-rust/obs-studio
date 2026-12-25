/* From plugins/obs-filters/limiter-filter.c.h before its port (#7696), braces
 * added by this tree's clang-format: the
 * filter state, its envelope buffer, and the audio callback with the two steps
 * it runs. The wrapper supplies the libobs headers the build PCH would. */

struct limiter_data {
	obs_source_t *context;
	float *envelope_buf;
	size_t envelope_buf_len;

	float threshold;
	float below_threshold;
	float attack_gain;
	float release_gain;
	float output_gain;

	size_t num_channels;
	size_t sample_rate;
	float envelope;
	float slope;
};

static void limiter_resize_env_buffer(struct limiter_data *cd, size_t len)
{
	cd->envelope_buf_len = len;
	cd->envelope_buf = brealloc(cd->envelope_buf, len * sizeof(float));
}

#define LIMITER_CHUNK_FRAMES 256u
#define LIMITER_SUBNORMAL_FLOOR 1e-20f

static inline float limiter_maxf(float a, float b)
{
	return a > b ? a : b;
}

static float limiter_analyze_envelope(struct limiter_data *cd, float **samples, const uint32_t num_samples)
{
	if (cd->envelope_buf_len < num_samples) {
		limiter_resize_env_buffer(cd, num_samples);
	}

	const float attack_gain = cd->attack_gain;
	const float release_gain = cd->release_gain;
	const float initial_env = cd->envelope;
	const bool params_finite = isfinite(initial_env) && initial_env >= 0.0f && isfinite(attack_gain) &&
				   isfinite(release_gain);
	float *envelope_buf = cd->envelope_buf;
	float max_env = 0.0f;
	bool initialized = false;
	float chan_env[LIMITER_CHUNK_FRAMES];

	for (size_t chan = 0; chan < cd->num_channels; ++chan) {
		const float *ch = samples[chan];
		if (!ch) {
			continue;
		}

		float env = initial_env;
		bool chan_finite = params_finite;
		float chan_max = 0.0f;

		for (uint32_t base = 0; base < num_samples; base += LIMITER_CHUNK_FRAMES) {
			uint32_t chunk = num_samples - base;
			if (chunk > LIMITER_CHUNK_FRAMES) {
				chunk = LIMITER_CHUNK_FRAMES;
			}
			const float *src = ch + base;
			float *dst = envelope_buf + base;

			if (chan_finite) {
				const float env_before = env;
				if (env < LIMITER_SUBNORMAL_FLOOR) {
					env = 0.0f;
				}

				if (!initialized) {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float env_in = fabsf(src[k]);
						const float g = (env < env_in) ? attack_gain : release_gain;
						env = env_in + g * (env - env_in);
						dst[k] = env;
						chan_max = limiter_maxf(chan_max, env);
					}
					if (isfinite(env)) {
						if (env < LIMITER_SUBNORMAL_FLOOR) {
							env = 0.0f;
						}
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
						if (env < LIMITER_SUBNORMAL_FLOOR) {
							env = 0.0f;
						}
						continue;
					}
				}

				/* Non-finite sample detected in this chunk: replay exact fmaxf path. */
				env = env_before;
				chan_finite = false;
			}

			if (!initialized) {
				memset(dst, 0, chunk * sizeof(dst[0]));
			}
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

	if (!initialized) {
		memset(envelope_buf, 0, num_samples * sizeof(envelope_buf[0]));
	}

	float last_env = envelope_buf[num_samples - 1];
	if (isfinite(last_env) && last_env >= 0.0f && last_env < LIMITER_SUBNORMAL_FLOOR) {
		last_env = 0.0f;
	}
	cd->envelope = last_env;
	return max_env;
}

static inline void limiter_process_compression(const struct limiter_data *cd, float **samples, uint32_t num_samples)
{
	/* Below the threshold the gain is exactly db_to_mul(0) = 1; the margin
	 * leaves samples near it on the exact path (#3190). */
	const float threshold = cd->threshold;
	const float slope = cd->slope;
	const float output_gain = cd->output_gain;
	const size_t num_channels = cd->num_channels;
	const float *env_buf = cd->envelope_buf;
	const float below_threshold = db_to_mul(threshold) * 0.9999f;
	float gains[LIMITER_CHUNK_FRAMES];

	for (uint32_t base = 0; base < num_samples; base += LIMITER_CHUNK_FRAMES) {
		uint32_t chunk = num_samples - base;
		if (chunk > LIMITER_CHUNK_FRAMES) {
			chunk = LIMITER_CHUNK_FRAMES;
		}

		bool all_unity = (output_gain == 1.0f);
		float cached_env = -1.0f;
		float cached_gain = output_gain;
		const float *env_slice = env_buf + base;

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

		if (all_unity) {
			continue;
		}

		for (size_t c = 0; c < num_channels; ++c) {
			float *dst = samples[c];
			if (!dst) {
				continue;
			}
			dst += base;
			for (uint32_t k = 0; k < chunk; ++k) {
				dst[k] *= gains[k];
			}
		}
	}
}

static struct obs_audio_data *limiter_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct limiter_data *cd = data;

	const uint32_t num_samples = audio->frames;
	if (num_samples == 0) {
		return audio;
	}

	float *samples[MAX_AV_PLANES];
	for (size_t c = 0; c < cd->num_channels; ++c) {
		samples[c] = (float *)audio->data[c];
	}
	const float max_env = limiter_analyze_envelope(cd, samples, num_samples);
	/* Every sample stays strictly below threshold with unity output gain:
	 * scaling by 1.0f is a bit-exact no-op (#6571). */
	if (max_env < cd->below_threshold && cd->output_gain == 1.0f) {
		return audio;
	}
	limiter_process_compression(cd, samples, num_samples);
	return audio;
}
