/* From plugins/obs-filters/compressor-filter.c.h before its port (#7696): the
 * filter state and the two steps its audio callback runs. The wrapper supplies
 * the libobs headers the build PCH would. */

struct compressor_data {
	obs_source_t *context;
	float *envelope_buf;
	size_t envelope_buf_len;

	float ratio;
	float threshold;
	float below_threshold;
	float attack_gain;
	float release_gain;
	float output_gain;

	size_t num_channels;
	size_t sample_rate;
	float envelope;
	float slope;

	pthread_mutex_t sidechain_update_mutex;
	uint64_t sidechain_check_time;
	obs_weak_source_t *weak_sidechain;
	volatile bool has_sidechain;
	char *sidechain_name;

	pthread_mutex_t sidechain_mutex;
	struct deque sidechain_data[MAX_AUDIO_CHANNELS];
	float *sidechain_buf[MAX_AUDIO_CHANNELS];
	size_t max_sidechain_frames;
};

#define COMPRESSOR_CHUNK_FRAMES 256u
#define COMPRESSOR_SUBNORMAL_FLOOR 1e-20f

static inline float compressor_maxf(float a, float b)
{
	return a > b ? a : b;
}

static float compressor_analyze_channels(struct compressor_data *cd, float **channels, const uint32_t num_samples)
{
	const float attack_gain = cd->attack_gain;
	const float release_gain = cd->release_gain;
	const float initial_env = cd->envelope;
	const bool params_finite = isfinite(initial_env) && initial_env >= 0.0f && isfinite(attack_gain) &&
				   isfinite(release_gain);
	float *envelope_buf = cd->envelope_buf;
	float max_env = 0.0f;
	bool initialized = false;
	float chan_env[COMPRESSOR_CHUNK_FRAMES];

	for (size_t chan = 0; chan < cd->num_channels; ++chan) {
		const float *ch = channels[chan];
		if (!ch) {
			continue;
		}

		float env = initial_env;
		bool chan_finite = params_finite;
		float chan_max = 0.0f;

		for (uint32_t base = 0; base < num_samples; base += COMPRESSOR_CHUNK_FRAMES) {
			uint32_t chunk = num_samples - base;
			if (chunk > COMPRESSOR_CHUNK_FRAMES) {
				chunk = COMPRESSOR_CHUNK_FRAMES;
			}
			const float *src = ch + base;
			float *dst = envelope_buf + base;

			if (chan_finite) {
				const float env_before = env;
				if (env < COMPRESSOR_SUBNORMAL_FLOOR) {
					env = 0.0f;
				}

				if (!initialized) {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float env_in = fabsf(src[k]);
						const float g = (env < env_in) ? attack_gain : release_gain;
						env = env_in + g * (env - env_in);
						dst[k] = env;
						chan_max = compressor_maxf(chan_max, env);
					}
					if (isfinite(env)) {
						if (env < COMPRESSOR_SUBNORMAL_FLOOR) {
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
							const float merged = compressor_maxf(dst[k], chan_env[k]);
							dst[k] = merged;
							chan_max = compressor_maxf(chan_max, merged);
						}
						if (env < COMPRESSOR_SUBNORMAL_FLOOR) {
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
	if (isfinite(last_env) && last_env >= 0.0f && last_env < COMPRESSOR_SUBNORMAL_FLOOR) {
		last_env = 0.0f;
	}
	cd->envelope = last_env;
	return max_env;
}

static inline void process_compression(const struct compressor_data *cd, float **samples, uint32_t num_samples)
{
	const float slope = cd->slope;
	const float threshold = cd->threshold;
	const float output_gain = cd->output_gain;
	const size_t num_channels = cd->num_channels;
	const float *env_buf = cd->envelope_buf;

	/* Unity ratio (slope == 0): fminf(0, 0 * x) == 0 so gain is always 1.0f. */
	if (slope == 0.0f) {
		if (output_gain == 1.0f) {
			return;
		}
		for (size_t c = 0; c < num_channels; ++c) {
			float *dst = samples[c];
			if (!dst) {
				continue;
			}
			for (size_t i = 0; i < num_samples; ++i) {
				dst[i] *= output_gain;
			}
		}
		return;
	}

	/* Below the threshold the gain is exactly db_to_mul(0) = 1. The margin
	 * keeps log10f rounding from deciding a sample near the threshold, so
	 * those still take the exact path and the output stays bit-identical
	 * (#3190). */
	const float below_threshold = db_to_mul(threshold) * 0.9999f;
	float gains[COMPRESSOR_CHUNK_FRAMES];

	for (uint32_t base = 0; base < num_samples; base += COMPRESSOR_CHUNK_FRAMES) {
		uint32_t chunk = num_samples - base;
		if (chunk > COMPRESSOR_CHUNK_FRAMES) {
			chunk = COMPRESSOR_CHUNK_FRAMES;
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
