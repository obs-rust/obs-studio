/* From plugins/obs-filters/expander-filter.c.h before its port (#7696): the
 * state and the audio callback of the expander and the upward compressor. The
 * wrapper supplies the libobs headers the build PCH would. */

struct expander_data {
	obs_source_t *context;
	float *envelope_buf[MAX_AUDIO_CHANNELS];
	size_t envelope_buf_len;

	float ratio;
	float threshold;
	float attack_gain;
	float release_gain;
	float output_gain;

	size_t num_channels;
	size_t sample_rate;
	size_t rmscoef_sample_rate;
	float rmscoef;
	float envelope[MAX_AUDIO_CHANNELS];
	float slope;
	int detector;
	float runave[MAX_AUDIO_CHANNELS];
	bool is_gate;
	float *runaverage[MAX_AUDIO_CHANNELS];
	size_t runaverage_len;
	float *gain_db[MAX_AUDIO_CHANNELS];
	size_t gain_db_len;
	float gain_db_buf[MAX_AUDIO_CHANNELS];
	float *env_in;
	size_t env_in_len;
	bool is_upwcomp;
	float knee;
};

enum {
	RMS_DETECT,
	RMS_STILLWELL_DETECT,
	PEAK_DETECT,
	NO_DETECT,
};

#define EXPANDER_CHUNK_FRAMES 256u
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
		if (bits > max_abs) {
			max_abs = bits;
		}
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

static inline void process_sample(size_t idx, float *samples, float *env_buf, float *gain_db, bool is_upwcomp,
				  float channel_gain, float threshold, float slope, float attack_gain,
				  float inv_attack_gain, float release_gain, float inv_release_gain, float output_gain,
				  float knee)
{
	/* --------------------------------- */
	/* gain stage of expansion           */

	float env_db = mul_to_db(env_buf[idx]);
	float diff = threshold - env_db;

	if (is_upwcomp && env_db <= (threshold - 60.0f) / 2.0f) {
		diff = env_db + 60.0f > 0.0f ? env_db + 60.0f : 0.0f;
	}

	float gain = 0.0f;
	float prev_gain = 0.0f;
	// Note that the gain is always >= 0 for the upward compressor
	// but is always <=0 for the expander.
	if (is_upwcomp) {
		prev_gain = idx > 0 ? fmaxf(gain_db[idx - 1], 0.0f) : fmaxf(channel_gain, 0.0f);
		// gain above knee (included for clarity):
		if (env_db >= threshold + knee / 2.0f) {
			gain = 0.0f;
		}
		// gain below knee:
		if (threshold - knee / 2.0f >= env_db) {
			gain = slope * diff;
		}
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

	if (gain > prev_gain) {
		gain_db[idx] = attack_gain * prev_gain + inv_attack_gain * gain;
	} else {
		gain_db[idx] = release_gain * prev_gain + inv_release_gain * gain;
	}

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

	if (detector == RMS_DETECT) {
		const float s0 = dst[0];
		ra = rmscoef * ra + inv_rmscoef * (s0 * s0);
		env_buf[0] = fmaxf(0.0f, sqrtf(fmaxf(ra, 0.0f)));
		for (uint32_t k = 1; k < chunk; ++k) {
			const float s = dst[k];
			ra = rmscoef * ra + inv_rmscoef * (s * s);
			env_buf[k] = fmaxf(0.0f, sqrtf(ra));
		}
		*runave_io = ra;
	} else if (detector == PEAK_DETECT) {
		for (uint32_t k = 0; k < chunk; ++k) {
			env_buf[k] = fmaxf(0.0f, fabsf(dst[k]));
		}
		const float last = dst[chunk - 1];
		*runave_io = last * last;
	} else {
		memset(env_buf, 0, chunk * sizeof(float));
		*runave_io = 0.0f;
	}
	*env_last_io = env_buf[chunk - 1];

	const float channel_gain = *gain_db_io;
	for (uint32_t k = 0; k < chunk; ++k) {
		process_sample(k, dst, env_buf, gain_buf, is_upwcomp, channel_gain, threshold, slope, attack_gain,
			       inv_attack_gain, release_gain, inv_release_gain, output_gain, knee);
	}
	*gain_db_io = gain_buf[chunk - 1];
}

static struct obs_audio_data *expander_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct expander_data *cd = data;

	const uint32_t num_samples = audio->frames;
	if (num_samples == 0) {
		return audio;
	}

	if (cd->rmscoef_sample_rate != cd->sample_rate) {
		cd->rmscoef_sample_rate = cd->sample_rate;
		cd->rmscoef = cd->sample_rate > 0 ? exp2f(-100.0f / (float)cd->sample_rate) : 0.0f;
	}

	const float rmscoef = cd->rmscoef;
	const float inv_rmscoef = 1.0f - rmscoef;
	const float attack_gain = cd->attack_gain;
	const float release_gain = cd->release_gain;
	const float inv_attack_gain = 1.0f - attack_gain;
	const float inv_release_gain = 1.0f - release_gain;
	const float threshold = cd->threshold;
	const float slope = cd->slope;
	const float output_gain = cd->output_gain;
	const bool is_upwcomp = cd->is_upwcomp;
	const float knee = cd->knee;
	const int detector = cd->detector;
	const bool is_rms = (detector == RMS_DETECT);
	const bool is_peak = (detector == PEAK_DETECT);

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

	for (size_t chan = 0; chan < cd->num_channels; ++chan) {
		float *ch = (float *)audio->data[chan];
		if (!ch) {
			continue;
		}

		float ra = cd->runave[chan];
		float env_last = cd->envelope[chan];
		float prev_gain = cd->gain_db_buf[chan];

		for (uint32_t base = 0; base < num_samples; base += EXPANDER_CHUNK_FRAMES) {
			uint32_t chunk = num_samples - base;
			if (chunk > EXPANDER_CHUNK_FRAMES) {
				chunk = EXPANDER_CHUNK_FRAMES;
			}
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
					if (ra < EXPANDER_SUBNORMAL_FLOOR) {
						ra = 0.0f;
					}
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
						if (env_db <= mid_floor) {
							diff = expander_maxf(env_db + 60.0f, 0.0f);
						}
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
					for (uint32_t k = 0; k < chunk; ++k) {
						dst[k] *= output_gain;
					}
				}
				continue;
			}

			if (!is_upwcomp) {
				if (all_zero_target) {
					for (uint32_t k = 0; k < chunk; ++k) {
						prev_gain = attack_gain * prev_gain;
						if (prev_gain > -EXPANDER_GAIN_ZERO_EPS && prev_gain < 0.0f) {
							prev_gain = 0.0f;
						}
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
						    prev_gain < 0.0f) {
							prev_gain = 0.0f;
						}
						gain_buf[k] = prev_gain;
					}
				}

				if (all_floor_target && gain_buf[0] == gain_buf[chunk - 1]) {
					const float g = expander_fast_exp2f(gain_buf[0] * db_to_log2) * output_gain;
					for (uint32_t k = 0; k < chunk; ++k) {
						dst[k] *= g;
					}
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
						if (prev_gain < EXPANDER_GAIN_ZERO_EPS) {
							prev_gain = 0.0f;
						}
						gain_buf[k] = prev_gain;
					}
				} else {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float target = target_buf[k];
						const bool atk = target > prev_gain;
						const float c = atk ? attack_gain : release_gain;
						const float ic = atk ? inv_attack_gain : inv_release_gain;
						float cur = c * prev_gain + ic * target;
						if (target == 0.0f && cur < EXPANDER_GAIN_ZERO_EPS) {
							cur = 0.0f;
						}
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

		cd->runave[chan] = ra;
		cd->envelope[chan] = env_last;
		cd->gain_db_buf[chan] = prev_gain;
	}

	return audio;
}
