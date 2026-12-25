/* From plugins/obs-filters/noise-gate-filter.c.h before its port (#7696): the
 * filter state and the audio callback with its helpers. The wrapper supplies
 * the libobs headers the build PCH would. */

struct noise_gate_data {
	obs_source_t *context;

	float sample_rate_i;
	size_t channels;

	float open_threshold;
	float close_threshold;
	float decay_rate;
	float attack_rate;
	float release_rate;
	float hold_time;

	bool is_open;
	float attenuation;
	float level;
	float held_time;
};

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
		if (bits > max_abs) {
			max_abs = bits;
		}
	}
	return max_abs < 0x7f800000u;
}

static struct obs_audio_data *noise_gate_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct noise_gate_data *ng = data;

	const float close_threshold = ng->close_threshold;
	const float open_threshold = ng->open_threshold;
	const float sample_rate_i = ng->sample_rate_i;
	const float release_rate = ng->release_rate;
	const float attack_rate = ng->attack_rate;
	const float decay_rate = ng->decay_rate;
	const float hold_time = ng->hold_time;
	const size_t channels = ng->channels;
	const uint32_t frames = audio->frames;
	if (channels == 0 || frames == 0) {
		return audio;
	}

	float *adata[MAX_AV_PLANES];
	for (size_t c = 0; c < channels; ++c) {
		adata[c] = (float *)audio->data[c];
	}

	bool is_open = ng->is_open;
	float attenuation = ng->attenuation;
	float level = ng->level;
	float held_time = ng->held_time;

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
				if (cur_level > open_threshold && !is_open) {
					is_open = true;
				}
				if (level < close_threshold && is_open) {
					held_time = 0.0f;
					is_open = false;
				}
				level = noise_gate_maxf(level, cur_level) - decay_rate;
				if (is_open) {
					attenuation = noise_gate_minf(1.0f, attenuation + attack_rate);
				} else {
					held_time += sample_rate_i;
					if (held_time > hold_time) {
						attenuation = noise_gate_maxf(0.0f, attenuation - release_rate);
					}
				}
			} else {
				cur_level = fmaxf(a0, a1);
				if (cur_level > open_threshold && !is_open) {
					is_open = true;
				}
				if (level < close_threshold && is_open) {
					held_time = 0.0f;
					is_open = false;
				}
				level = fmaxf(level, cur_level) - decay_rate;
				if (is_open) {
					attenuation = fminf(1.0f, attenuation + attack_rate);
				} else {
					held_time += sample_rate_i;
					if (held_time > hold_time) {
						attenuation = fmaxf(0.0f, attenuation - release_rate);
					}
				}
			}
			if (attenuation != 1.0f) {
				ch0[i] *= attenuation;
				ch1[i] *= attenuation;
			}
		}

		ng->is_open = is_open;
		ng->attenuation = attenuation;
		ng->level = level;
		ng->held_time = held_time;
		return audio;
	}

	float peak[NOISE_GATE_CHUNK_FRAMES];
	float att[NOISE_GATE_CHUNK_FRAMES];

	for (uint32_t base = 0; base < frames; base += NOISE_GATE_CHUNK_FRAMES) {
		uint32_t chunk = frames - base;
		if (chunk > NOISE_GATE_CHUNK_FRAMES) {
			chunk = NOISE_GATE_CHUNK_FRAMES;
		}

		bool finite_chunk = state_params_finite && isfinite(attenuation) && isfinite(level) &&
				    isfinite(held_time);
		for (size_t c = 0; c < channels && finite_chunk; ++c) {
			if (!noise_gate_chunk_all_finite(adata[c] + base, chunk)) {
				finite_chunk = false;
			}
		}

		if (finite_chunk) {
			const float *ch0 = adata[0] + base;
			for (uint32_t k = 0; k < chunk; ++k) {
				peak[k] = fabsf(ch0[k]);
			}
			for (size_t j = 1; j < channels; j++) {
				const float *chj = adata[j] + base;
				for (uint32_t k = 0; k < chunk; ++k) {
					peak[k] = noise_gate_maxf(peak[k], fabsf(chj[k]));
				}
			}

			bool all_one = true;
			bool all_zero = true;
			for (uint32_t k = 0; k < chunk; ++k) {
				const float cur_level = peak[k];

				if (cur_level > open_threshold && !is_open) {
					is_open = true;
				}
				if (level < close_threshold && is_open) {
					held_time = 0.0f;
					is_open = false;
				}

				level = noise_gate_maxf(level, cur_level) - decay_rate;

				if (is_open) {
					attenuation = noise_gate_minf(1.0f, attenuation + attack_rate);
				} else {
					held_time += sample_rate_i;
					if (held_time > hold_time) {
						attenuation = noise_gate_maxf(0.0f, attenuation - release_rate);
					}
				}

				att[k] = attenuation;
				if (attenuation != 1.0f) {
					all_one = false;
				}
				if (attenuation != 0.0f) {
					all_zero = false;
				}
			}

			if (!all_one) {
				if (all_zero) {
					for (size_t c = 0; c < channels; ++c) {
						float *dst = adata[c] + base;
						for (uint32_t k = 0; k < chunk; ++k) {
							dst[k] *= 0.0f;
						}
					}
				} else {
					for (size_t c = 0; c < channels; ++c) {
						float *dst = adata[c] + base;
						for (uint32_t k = 0; k < chunk; ++k) {
							dst[k] *= att[k];
						}
					}
				}
			}
			continue;
		}

		for (uint32_t k = 0; k < chunk; ++k) {
			const size_t i = (size_t)(base + k);
			float cur_level = fabsf(adata[0][i]);
			for (size_t j = 1; j < channels; j++) {
				cur_level = fmaxf(cur_level, fabsf(adata[j][i]));
			}

			if (cur_level > open_threshold && !is_open) {
				is_open = true;
			}
			if (level < close_threshold && is_open) {
				held_time = 0.0f;
				is_open = false;
			}

			level = fmaxf(level, cur_level) - decay_rate;

			if (is_open) {
				attenuation = fminf(1.0f, attenuation + attack_rate);
			} else {
				held_time += sample_rate_i;
				if (held_time > hold_time) {
					attenuation = fmaxf(0.0f, attenuation - release_rate);
				}
			}

			if (attenuation != 1.0f) {
				for (size_t c = 0; c < channels; ++c) {
					adata[c][i] *= attenuation;
				}
			}
		}
	}

	ng->is_open = is_open;
	ng->attenuation = attenuation;
	ng->level = level;
	ng->held_time = held_time;

	return audio;
}
