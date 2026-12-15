/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Active-region numerical parity and subnormal/heap-churn regression tests for
 * the obs-filters audio DSP filters (expander/gate/upward compressor,
 * compressor, limiter, noise gate, 3-band EQ, gain) (#6571). */
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "../../plugins/obs-filters/compressor-filter.c.h"
#include "../../plugins/obs-filters/eq-filter.c.h"
#include "../../plugins/obs-filters/expander-filter.c.h"
#include "../../plugins/obs-filters/gain-filter.c.h"
#include "../../plugins/obs-filters/limiter-filter.c.h"
#include "../../plugins/obs-filters/noise-gate-filter.c.h"

const char *obs_module_text(const char *text)
{
	return text;
}

#define MAX_TEST_FRAMES 1024

static unsigned checks;
static unsigned failures;

static void check_msg(bool passed, const char *test, const char *detail)
{
	++checks;
	if (!passed) {
		if (failures < 16)
			fprintf(stderr, "FAIL [%s]: %s\n", test, detail);
		++failures;
	}
}

static bool same_float(float a, float b)
{
	if (isnan(a) && isnan(b))
		return true;
	return memcmp(&a, &b, sizeof(a)) == 0;
}

static bool near_float(float a, float b, float abs_tol, float rel_tol)
{
	if (isnan(a) && isnan(b))
		return true;
	if (isinf(a) && isinf(b))
		return (a > 0.0f) == (b > 0.0f);
	if (!isfinite(a) || !isfinite(b))
		return false;
	const float diff = fabsf(a - b);
	const float scale = fmaxf(fabsf(a), fabsf(b));
	return diff <= abs_tol + rel_tol * scale;
}

static void fill_signal(float buf[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES], size_t ch, uint32_t frames, float lo, float hi,
			uint32_t seed)
{
	for (size_t c = 0; c < ch; ++c) {
		for (uint32_t i = 0; i < frames; ++i) {
			const float t = (float)(i + seed * 37u) / (float)frames;
			const float env = lo + (hi - lo) * (0.5f + 0.5f * sinf(6.2831853f * 2.5f * t + (float)c));
			const float carrier =
				sinf(2.0f * 3.14159265f * (370.0f + 90.0f * (float)c) * (float)i / 48000.0f +
				     0.3f * (float)seed);
			buf[c][i] = env * carrier;
		}
	}
}

/* ------------------------------------------------------------------------- */
/* Verbatim reference implementations of the original scalar formulas        */

struct ref_expander_state {
	float runave[MAX_AUDIO_CHANNELS];
	float gain_db_buf[MAX_AUDIO_CHANNELS];
	float envelope[MAX_AUDIO_CHANNELS];
};

static void ref_expander_run(struct ref_expander_state *st, float **samples, uint32_t n, size_t num_channels,
			     size_t sample_rate, int detector, bool is_upwcomp, float threshold, float slope,
			     float attack_gain, float release_gain, float output_gain, float knee)
{
	static float env_buf[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];
	static float runaverage[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];
	static float env_in[MAX_TEST_FRAMES];
	static float gain_db[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];

	const float rmscoef = exp2f(-100.0f / (float)sample_rate);
	const float inv_atk = 1.0f - attack_gain;
	const float inv_rel = 1.0f - release_gain;

	for (size_t c = 0; c < MAX_AUDIO_CHANNELS; ++c) {
		memset(env_buf[c], 0, n * sizeof(float));
		memset(runaverage[c], 0, n * sizeof(float));
		memset(gain_db[c], 0, n * sizeof(float));
	}
	memset(env_in, 0, n * sizeof(float));

	for (size_t c = 0; c < num_channels; ++c) {
		if (!samples[c])
			continue;
		if (detector == RMS_DETECT) {
			runaverage[c][0] = rmscoef * st->runave[c] + (1.0f - rmscoef) * (samples[c][0] * samples[c][0]);
			env_in[0] = sqrtf(fmaxf(runaverage[c][0], 0.0f));
			for (uint32_t i = 1; i < n; ++i) {
				runaverage[c][i] = rmscoef * runaverage[c][i - 1] +
						   (1.0f - rmscoef) * (samples[c][i] * samples[c][i]);
				env_in[i] = sqrtf(runaverage[c][i]);
			}
		} else if (detector == PEAK_DETECT) {
			for (uint32_t i = 0; i < n; ++i)
				env_in[i] = fabsf(samples[c][i]);
			runaverage[c][n - 1] = samples[c][n - 1] * samples[c][n - 1];
		}
		st->runave[c] = runaverage[c][n - 1];
		for (uint32_t i = 0; i < n; ++i)
			env_buf[c][i] = fmaxf(env_buf[c][i], env_in[i]);
		st->envelope[c] = env_buf[c][n - 1];
	}

	for (size_t c = 0; c < num_channels; ++c) {
		if (!samples[c])
			continue;
		const float channel_gain = st->gain_db_buf[c];
		for (uint32_t i = 0; i < n; ++i) {
			const float env_db = mul_to_db(env_buf[c][i]);
			float diff = threshold - env_db;
			if (is_upwcomp && env_db <= (threshold - 60.0f) / 2.0f)
				diff = env_db + 60.0f > 0.0f ? env_db + 60.0f : 0.0f;

			float gain = 0.0f;
			float prev_gain = 0.0f;
			if (is_upwcomp) {
				prev_gain = i > 0 ? fmaxf(gain_db[c][i - 1], 0.0f) : fmaxf(channel_gain, 0.0f);
				if (env_db >= threshold + knee / 2.0f)
					gain = 0.0f;
				if (threshold - knee / 2.0f >= env_db)
					gain = slope * diff;
				if (env_db > threshold - knee / 2.0f && threshold + knee / 2.0f > env_db)
					gain = slope * powf(diff + knee / 2.0f, 2.0f) / (2.0f * knee);
			} else {
				prev_gain = i > 0 ? gain_db[c][i - 1] : channel_gain;
				gain = slope != 0.0f && diff > 0.0f ? fmaxf(slope * diff, -60.0f) : 0.0f;
			}

			if (gain > prev_gain)
				gain_db[c][i] = attack_gain * prev_gain + inv_atk * gain;
			else
				gain_db[c][i] = release_gain * prev_gain + inv_rel * gain;

			if (!is_upwcomp)
				gain = gain_db[c][i] < 0.0f ? db_to_mul(gain_db[c][i]) : 1.0f;
			else
				gain = db_to_mul(gain_db[c][i]);

			samples[c][i] *= gain * output_gain;
		}
		st->gain_db_buf[c] = gain_db[c][n - 1];
	}
}

static void ref_dynamics_run(float *env_state, float **det_samples, float **out_samples, uint32_t n,
			     size_t num_channels, float threshold, float slope, float attack_gain, float release_gain,
			     float output_gain)
{
	static float env_buf[MAX_TEST_FRAMES];
	memset(env_buf, 0, n * sizeof(float));
	for (size_t c = 0; c < num_channels; ++c) {
		if (!det_samples[c])
			continue;
		float env = *env_state;
		for (uint32_t i = 0; i < n; ++i) {
			const float env_in = fabsf(det_samples[c][i]);
			if (env < env_in)
				env = env_in + attack_gain * (env - env_in);
			else
				env = env_in + release_gain * (env - env_in);
			env_buf[i] = fmaxf(env_buf[i], env);
		}
	}
	*env_state = env_buf[n - 1];

	for (uint32_t i = 0; i < n; ++i) {
		const float env_db = mul_to_db(env_buf[i]);
		float gain = slope * (threshold - env_db);
		gain = db_to_mul(fminf(0.0f, gain));
		for (size_t c = 0; c < num_channels; ++c) {
			if (out_samples[c])
				out_samples[c][i] *= gain * output_gain;
		}
	}
}

static void ref_noise_gate_run(struct noise_gate_data *ng, float **adata, uint32_t frames)
{
	for (uint32_t i = 0; i < frames; ++i) {
		float cur_level = fabsf(adata[0][i]);
		for (size_t j = 1; j < ng->channels; ++j)
			cur_level = fmaxf(cur_level, fabsf(adata[j][i]));

		if (cur_level > ng->open_threshold && !ng->is_open)
			ng->is_open = true;
		if (ng->level < ng->close_threshold && ng->is_open) {
			ng->held_time = 0.0f;
			ng->is_open = false;
		}
		ng->level = fmaxf(ng->level, cur_level) - ng->decay_rate;

		if (ng->is_open) {
			ng->attenuation = fminf(1.0f, ng->attenuation + ng->attack_rate);
		} else {
			ng->held_time += ng->sample_rate_i;
			if (ng->held_time > ng->hold_time)
				ng->attenuation = fmaxf(0.0f, ng->attenuation - ng->release_rate);
		}

		for (size_t c = 0; c < ng->channels; ++c)
			adata[c][i] *= ng->attenuation;
	}
}

static void ref_eq_run(struct eq_data *eq, float **adata, uint32_t frames)
{
	for (size_t c = 0; c < eq->channels; ++c) {
		struct eq_channel_state *st = &eq->eqs[c];
		for (uint32_t i = 0; i < frames; ++i) {
			const float sample = adata[c][i];
			st->lf_delay0 += eq->lf * (sample - st->lf_delay0) + (1.0f / 4294967295.0f);
			st->lf_delay1 += eq->lf * (st->lf_delay0 - st->lf_delay1);
			st->lf_delay2 += eq->lf * (st->lf_delay1 - st->lf_delay2);
			st->lf_delay3 += eq->lf * (st->lf_delay2 - st->lf_delay3);
			const float l = st->lf_delay3;

			st->hf_delay0 += eq->hf * (sample - st->hf_delay0) + (1.0f / 4294967295.0f);
			st->hf_delay1 += eq->hf * (st->hf_delay0 - st->hf_delay1);
			st->hf_delay2 += eq->hf * (st->hf_delay1 - st->hf_delay2);
			st->hf_delay3 += eq->hf * (st->hf_delay2 - st->hf_delay3);
			const float h = st->sample_delay3 - st->hf_delay3;
			const float m = st->sample_delay3 - (h + l);

			st->sample_delay3 = st->sample_delay2;
			st->sample_delay2 = st->sample_delay1;
			st->sample_delay1 = sample;

			adata[c][i] = l * eq->low_gain + m * eq->mid_gain + h * eq->high_gain;
		}
	}
}

/* ------------------------------------------------------------------------- */
/* 1. Expander / Gate / Upward Compressor parity, subnormal & heap checks    */

static void test_expander_parity_and_edges(void)
{
	static float buf_a[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];
	static float buf_b[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];

	const float down_ratios[] = {1.0f, 1.05f, 1.5f, 2.0f, 4.0f, 10.0f, 20.0f};
	const float upw_ratios[] = {0.0f, 0.25f, 0.5f, 0.9f, 1.0f};
	const float thresholds[] = {-60.0f, -40.0f, -20.0f, -6.0f, 0.0f};
	const float knees[] = {0.0f, 6.0f, 10.0f, 20.0f};
	const uint32_t block_sizes[] = {1, 7, 255, 256, 257, 1024};
	const int detectors[] = {RMS_DETECT, PEAK_DETECT};

	/* Downward expander / gate full active-region sweep */
	for (size_t d = 0; d < sizeof(detectors) / sizeof(detectors[0]); ++d) {
		for (size_t r = 0; r < sizeof(down_ratios) / sizeof(down_ratios[0]); ++r) {
			for (size_t t = 0; t < sizeof(thresholds) / sizeof(thresholds[0]); ++t) {
				struct expander_data *cd = bzalloc(sizeof(*cd));
				cd->num_channels = 2;
				cd->sample_rate = 48000;
				cd->ratio = down_ratios[r];
				cd->slope = 1.0f - down_ratios[r];
				cd->threshold = thresholds[t];
				cd->attack_gain = gain_coefficient(48000, 0.010f);
				cd->release_gain = gain_coefficient(48000, 0.050f);
				cd->output_gain = (t & 1u) ? 1.5f : 1.0f;
				cd->detector = detectors[d];
				cd->is_upwcomp = false;

				struct ref_expander_state ref = {0};

				/* Multi-block sequence: quiet -> active -> loud -> silence */
				const float ranges[4][2] = {
					{0.0001f, 0.005f},
					{0.001f, 0.5f},
					{0.1f, 0.9f},
					{0.0f, 0.0f},
				};
				for (size_t b = 0; b < 4; ++b) {
					const uint32_t n = block_sizes[(r + t + b) % 6];
					fill_signal(buf_a, 2, n, ranges[b][0], ranges[b][1], (uint32_t)(r * 10 + b));
					memcpy(buf_b, buf_a, sizeof(buf_a));

					struct obs_audio_data audio = {0};
					audio.frames = n;
					float *ref_ptrs[MAX_AUDIO_CHANNELS] = {0};
					for (size_t c = 0; c < 2; ++c) {
						audio.data[c] = (uint8_t *)buf_a[c];
						ref_ptrs[c] = buf_b[c];
					}

					expander_filter_audio(cd, &audio);
					ref_expander_run(&ref, ref_ptrs, n, 2, 48000, detectors[d], false,
							 thresholds[t], cd->slope, cd->attack_gain, cd->release_gain,
							 cd->output_gain, 0.0f);

					bool ok = true;
					for (size_t c = 0; c < 2 && ok; ++c) {
						for (uint32_t i = 0; i < n; ++i) {
							if (down_ratios[r] == 1.0f) {
								if (!same_float(buf_a[c][i], buf_b[c][i])) {
									ok = false;
									break;
								}
							} else if (!near_float(buf_a[c][i], buf_b[c][i], 5e-6f,
									       2e-5f)) {
								ok = false;
								break;
							}
						}
					}
					check_msg(ok, "expander_downward_parity",
						  "output diverged beyond tolerance vs reference");
				}
				expander_destroy(cd);
			}
		}
	}

	/* Upward compressor full sweep including edge threshold=-60, knee=20 */
	for (size_t d = 0; d < sizeof(detectors) / sizeof(detectors[0]); ++d) {
		for (size_t r = 0; r < sizeof(upw_ratios) / sizeof(upw_ratios[0]); ++r) {
			for (size_t t = 0; t < sizeof(thresholds) / sizeof(thresholds[0]); ++t) {
				for (size_t k = 0; k < sizeof(knees) / sizeof(knees[0]); ++k) {
					struct expander_data *cd = bzalloc(sizeof(*cd));
					cd->num_channels = 2;
					cd->sample_rate = 48000;
					cd->ratio = upw_ratios[r];
					cd->slope = 1.0f - upw_ratios[r];
					cd->threshold = thresholds[t];
					cd->attack_gain = gain_coefficient(48000, 0.010f);
					cd->release_gain = gain_coefficient(48000, 0.050f);
					cd->output_gain = (k & 1u) ? 0.75f : 1.0f;
					cd->detector = detectors[d];
					cd->is_upwcomp = true;
					cd->knee = knees[k];

					struct ref_expander_state ref = {0};

					const float ranges[4][2] = {
						{0.0f, 0.0f},
						{0.0005f, 0.02f},
						{0.02f, 0.3f},
						{0.4f, 0.9f},
					};
					for (size_t b = 0; b < 4; ++b) {
						const uint32_t n = block_sizes[(r + k + b) % 6];
						fill_signal(buf_a, 2, n, ranges[b][0], ranges[b][1],
							    (uint32_t)(t * 10 + b));
						/* Inject exact silence on first few samples of mixed blocks */
						if (b == 1 && n >= 4) {
							buf_a[0][0] = 0.0f;
							buf_a[0][1] = 0.0f;
						}
						memcpy(buf_b, buf_a, sizeof(buf_a));

						struct obs_audio_data audio = {0};
						audio.frames = n;
						float *ref_ptrs[MAX_AUDIO_CHANNELS] = {0};
						for (size_t c = 0; c < 2; ++c) {
							audio.data[c] = (uint8_t *)buf_a[c];
							ref_ptrs[c] = buf_b[c];
						}

						expander_filter_audio(cd, &audio);
						ref_expander_run(&ref, ref_ptrs, n, 2, 48000, detectors[d], true,
								 thresholds[t], cd->slope, cd->attack_gain,
								 cd->release_gain, cd->output_gain, knees[k]);

						bool ok = true;
						for (size_t c = 0; c < 2 && ok; ++c) {
							for (uint32_t i = 0; i < n; ++i) {
								if (!near_float(buf_a[c][i], buf_b[c][i], 2e-5f,
										5e-5f)) {
									ok = false;
									break;
								}
							}
						}
						check_msg(ok, "upward_compressor_parity",
							  "output diverged beyond tolerance vs reference");
					}
					expander_destroy(cd);
				}
			}
		}
	}

	/* Multi-channel (6ch + NULL channel), NaN, +Inf, -Inf, subnormals */
	{
		struct expander_data *cd = bzalloc(sizeof(*cd));
		cd->num_channels = 6;
		cd->sample_rate = 48000;
		cd->ratio = 2.5f;
		cd->slope = 1.0f - 2.5f;
		cd->threshold = -30.0f;
		cd->attack_gain = gain_coefficient(48000, 0.010f);
		cd->release_gain = gain_coefficient(48000, 0.050f);
		cd->output_gain = 1.0f;
		cd->detector = PEAK_DETECT;

		struct ref_expander_state ref = {0};
		fill_signal(buf_a, 6, 300, 0.002f, 0.2f, 1);
		buf_a[0][10] = 1e-40f;
		buf_a[0][11] = -1e-40f;
		buf_a[1][20] = NAN;
		buf_a[2][30] = INFINITY;
		buf_a[3][40] = -INFINITY;
		memcpy(buf_b, buf_a, sizeof(buf_a));

		struct obs_audio_data audio = {0};
		audio.frames = 300;
		float *ref_ptrs[MAX_AUDIO_CHANNELS] = {0};
		for (size_t c = 0; c < 6; ++c) {
			audio.data[c] = (uint8_t *)buf_a[c];
			ref_ptrs[c] = buf_b[c];
		}

		expander_filter_audio(cd, &audio);
		ref_expander_run(&ref, ref_ptrs, 300, 6, 48000, PEAK_DETECT, false, -30.0f, cd->slope, cd->attack_gain,
				 cd->release_gain, 1.0f, 0.0f);

		bool ok = true;
		for (size_t c = 0; c < 6 && ok; ++c) {
			for (uint32_t i = 0; i < 300; ++i) {
				if (!near_float(buf_a[c][i], buf_b[c][i], 5e-6f, 2e-5f)) {
					ok = false;
					break;
				}
			}
		}
		check_msg(ok, "expander_6ch_nonfinite", "6ch/NULL/NaN/Inf/subnormal diverged from reference");
		expander_destroy(cd);
	}

	/* RED check 1: expander must not allocate 25 per-block scratch buffers on filter_audio */
	{
		struct expander_data *cd = bzalloc(sizeof(*cd));
		cd->num_channels = 2;
		cd->sample_rate = 48000;
		cd->ratio = 2.0f;
		cd->slope = -1.0f;
		cd->threshold = -40.0f;
		cd->attack_gain = gain_coefficient(48000, 0.010f);
		cd->release_gain = gain_coefficient(48000, 0.050f);
		cd->output_gain = 1.0f;
		cd->detector = RMS_DETECT;

		fill_signal(buf_a, 2, 1024, 0.001f, 0.1f, 0);
		struct obs_audio_data audio = {0};
		audio.frames = 1024;
		audio.data[0] = (uint8_t *)buf_a[0];
		audio.data[1] = (uint8_t *)buf_a[1];
		expander_filter_audio(cd, &audio);

		check_msg(cd->runaverage[0] == NULL && cd->env_in == NULL && cd->gain_db[0] == NULL &&
				  cd->envelope_buf[0] == NULL,
			  "expander_no_heap_scratch", "expander_filter_audio allocated per-block heap scratch arrays");
		expander_destroy(cd);
	}

	/* RED check 2: expander & upward compressor gain_db_buf and runave must not decay into subnormals */
	for (int upw = 0; upw <= 1; ++upw) {
		struct expander_data *cd = bzalloc(sizeof(*cd));
		cd->num_channels = 2;
		cd->sample_rate = 48000;
		cd->ratio = upw ? 0.5f : 2.0f;
		cd->slope = 1.0f - cd->ratio;
		cd->threshold = upw ? -20.0f : -40.0f;
		cd->attack_gain = gain_coefficient(48000, 0.010f);
		cd->release_gain = gain_coefficient(48000, 0.050f);
		cd->output_gain = 1.0f;
		cd->detector = RMS_DETECT;
		cd->is_upwcomp = upw != 0;
		cd->knee = upw ? 10.0f : 0.0f;

		struct obs_audio_data audio = {0};
		audio.frames = 1024;
		audio.data[0] = (uint8_t *)buf_a[0];
		audio.data[1] = (uint8_t *)buf_a[1];

		/* Drive active gain first */
		for (int blk = 0; blk < 10; ++blk) {
			fill_signal(buf_a, 2, 1024, upw ? 0.05f : 0.0005f, upw ? 0.12f : 0.002f, (uint32_t)blk);
			expander_filter_audio(cd, &audio);
		}
		/* Then sustained loud signal above threshold/knee (~10s): must reach exact 0.0f, never subnormal */
		for (int blk = 0; blk < 500; ++blk) {
			fill_signal(buf_a, 2, 1024, 0.5f, 0.8f, (uint32_t)blk);
			expander_filter_audio(cd, &audio);
		}
		check_msg(fpclassify(cd->gain_db_buf[0]) != FP_SUBNORMAL && cd->gain_db_buf[0] == 0.0f,
			  upw ? "upwcomp_no_gain_subnormal" : "expander_no_gain_subnormal",
			  "gain_db_buf decayed into subnormals instead of flushing to 0.0f");

		/* Then sustained silence (~2s): RMS runave must flush to 0.0f, never subnormal */
		for (int blk = 0; blk < 120; ++blk) {
			memset(buf_a[0], 0, 1024 * sizeof(float));
			memset(buf_a[1], 0, 1024 * sizeof(float));
			expander_filter_audio(cd, &audio);
		}
		check_msg(fpclassify(cd->runave[0]) != FP_SUBNORMAL && cd->runave[0] == 0.0f,
			  upw ? "upwcomp_no_rms_subnormal" : "expander_no_rms_subnormal",
			  "RMS runave decayed into subnormals on silence");

		expander_destroy(cd);
	}
}

/* ------------------------------------------------------------------------- */
/* 2. Compressor & Limiter bit-exact parity + subnormal decay check          */

static void test_compressor_and_limiter_parity(void)
{
	static float buf_a[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];
	static float buf_b[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];

	const float ratios[] = {1.0f, 1.5f, 4.0f, 10.0f, 32.0f};
	const float thresholds[] = {-40.0f, -18.0f, -6.0f, 0.0f};
	const float out_gains[] = {0.5f, 1.0f, 1.5f};

	for (size_t r = 0; r < sizeof(ratios) / sizeof(ratios[0]); ++r) {
		for (size_t t = 0; t < sizeof(thresholds) / sizeof(thresholds[0]); ++t) {
			struct compressor_data *cd = bzalloc(sizeof(*cd));
			cd->num_channels = 6;
			cd->sample_rate = 48000;
			cd->ratio = ratios[r];
			cd->slope = 1.0f - (1.0f / ratios[r]);
			cd->threshold = thresholds[t];
			cd->below_threshold = db_to_mul(thresholds[t]) * 0.9999f;
			cd->attack_gain = compressor_gain_coefficient(48000, 6.0f / 1000.0f);
			cd->release_gain = compressor_gain_coefficient(48000, 60.0f / 1000.0f);
			cd->output_gain = out_gains[(r + t) % 3];

			float ref_env = 0.0f;
			const float ranges[3][2] = {
				{0.005f, 0.02f},
				{0.05f, 0.8f},
				{0.4f, 1.2f},
			};
			for (size_t b = 0; b < 3; ++b) {
				const uint32_t n = (b == 1) ? 513 : 1024;
				fill_signal(buf_a, 6, n, ranges[b][0], ranges[b][1], (uint32_t)(r + b));
				if (b == 1) {
					buf_a[0][17] = NAN;
					buf_a[1][33] = INFINITY;
					buf_a[2][49] = -INFINITY;
				}
				memcpy(buf_b, buf_a, sizeof(buf_a));

				struct obs_audio_data audio = {0};
				audio.frames = n;
				float *ref_ptrs[MAX_AUDIO_CHANNELS] = {0};
				for (size_t c = 0; c < 6; ++c) {
					if (c == 4)
						continue;
					audio.data[c] = (uint8_t *)buf_a[c];
					ref_ptrs[c] = buf_b[c];
				}

				compressor_filter_audio(cd, &audio);
				ref_dynamics_run(&ref_env, ref_ptrs, ref_ptrs, n, 6, thresholds[t], cd->slope,
						 cd->attack_gain, cd->release_gain, cd->output_gain);

				bool ok = true;
				for (size_t c = 0; c < 6 && ok; ++c) {
					if (c == 4)
						continue;
					for (uint32_t i = 0; i < n; ++i) {
						if (!same_float(buf_a[c][i], buf_b[c][i])) {
							ok = false;
							break;
						}
					}
				}
				check_msg(ok, "compressor_bit_exact_parity",
					  "compressor output differed from bit-exact reference");
			}
			bfree(cd->envelope_buf);
			for (size_t c = 0; c < MAX_AUDIO_CHANNELS; ++c)
				bfree(cd->sidechain_buf[c]);
			bfree(cd);
		}
	}

	/* Compressor sidechain active parity */
	{
		struct compressor_data *cd = bzalloc(sizeof(*cd));
		pthread_mutex_init(&cd->sidechain_mutex, NULL);
		pthread_mutex_init(&cd->sidechain_update_mutex, NULL);
		cd->num_channels = 2;
		cd->sample_rate = 48000;
		cd->ratio = 8.0f;
		cd->slope = 1.0f - (1.0f / 8.0f);
		cd->threshold = -18.0f;
		cd->below_threshold = db_to_mul(-18.0f) * 0.9999f;
		cd->attack_gain = compressor_gain_coefficient(48000, 6.0f / 1000.0f);
		cd->release_gain = compressor_gain_coefficient(48000, 60.0f / 1000.0f);
		cd->output_gain = 1.0f;
		compressor_resize_env_buffer(cd, 512);

		static float sc[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];
		fill_signal(sc, 2, 512, 0.1f, 0.8f, 7);
		fill_signal(buf_a, 2, 512, 0.05f, 0.4f, 3);
		memcpy(buf_b, buf_a, sizeof(buf_a));

		for (size_t c = 0; c < 2; ++c)
			deque_push_back(&cd->sidechain_data[c], sc[c], 512 * sizeof(float));

		float *samples_a[MAX_AUDIO_CHANNELS] = {buf_a[0], buf_a[1], NULL};
		float *samples_b[MAX_AUDIO_CHANNELS] = {buf_b[0], buf_b[1], NULL};
		float *sc_ptrs[MAX_AUDIO_CHANNELS] = {sc[0], sc[1], NULL};

		const float max_env = analyze_sidechain(cd, 512);
		(void)max_env;
		process_compression(cd, samples_a, 512);

		float ref_env = 0.0f;
		ref_dynamics_run(&ref_env, sc_ptrs, samples_b, 512, 2, -18.0f, cd->slope, cd->attack_gain,
				 cd->release_gain, 1.0f);

		bool ok = true;
		for (size_t c = 0; c < 2 && ok; ++c)
			for (uint32_t i = 0; i < 512; ++i)
				if (!same_float(buf_a[c][i], buf_b[c][i])) {
					ok = false;
					break;
				}
		check_msg(ok, "compressor_sidechain_parity", "sidechain compression differed from reference");
		compressor_destroy(cd);
	}

	/* Limiter bit-exact parity (below, active, crossing, 6ch, NULL, NaN/Inf) */
	for (size_t t = 0; t < sizeof(thresholds) / sizeof(thresholds[0]); ++t) {
		struct limiter_data *ld = bzalloc(sizeof(*ld));
		ld->num_channels = 6;
		ld->sample_rate = 48000;
		ld->threshold = thresholds[t];
		ld->below_threshold = db_to_mul(thresholds[t]) * 0.9999f;
		ld->attack_gain = limiter_gain_coefficient(48000, 0.001f / 1000.0f);
		ld->release_gain = limiter_gain_coefficient(48000, 60.0f / 1000.0f);
		ld->output_gain = 1.0f;
		ld->slope = 1.0f;

		float ref_env = 0.0f;
		const float ranges[3][2] = {
			{0.005f, 0.05f},
			{0.1f, 1.2f},
			{0.6f, 1.5f},
		};
		for (size_t b = 0; b < 3; ++b) {
			const uint32_t n = (b == 1) ? 515 : 1024;
			fill_signal(buf_a, 6, n, ranges[b][0], ranges[b][1], (uint32_t)(t * 5 + b));
			if (b == 1) {
				buf_a[0][25] = NAN;
				buf_a[1][26] = INFINITY;
			}
			memcpy(buf_b, buf_a, sizeof(buf_a));

			struct obs_audio_data audio = {0};
			audio.frames = n;
			float *ref_ptrs[MAX_AUDIO_CHANNELS] = {0};
			for (size_t c = 0; c < 6; ++c) {
				if (c == 3)
					continue;
				audio.data[c] = (uint8_t *)buf_a[c];
				ref_ptrs[c] = buf_b[c];
			}

			limiter_filter_audio(ld, &audio);
			ref_dynamics_run(&ref_env, ref_ptrs, ref_ptrs, n, 6, thresholds[t], 1.0f, ld->attack_gain,
					 ld->release_gain, 1.0f);

			bool ok = true;
			for (size_t c = 0; c < 6 && ok; ++c) {
				if (c == 3)
					continue;
				for (uint32_t i = 0; i < n; ++i) {
					if (!same_float(buf_a[c][i], buf_b[c][i])) {
						ok = false;
						break;
					}
				}
			}
			check_msg(ok, "limiter_bit_exact_parity", "limiter output differed from bit-exact reference");
		}
		limiter_destroy(ld);
	}

	/* RED check 3: compressor & limiter envelopes must not decay into subnormals on silence */
	{
		struct compressor_data *cd = bzalloc(sizeof(*cd));
		cd->num_channels = 2;
		cd->sample_rate = 48000;
		cd->ratio = 4.0f;
		cd->slope = 0.75f;
		cd->threshold = -18.0f;
		cd->below_threshold = db_to_mul(-18.0f) * 0.9999f;
		cd->attack_gain = compressor_gain_coefficient(48000, 6.0f / 1000.0f);
		cd->release_gain = compressor_gain_coefficient(48000, 60.0f / 1000.0f);
		cd->output_gain = 1.0f;

		struct limiter_data *ld = bzalloc(sizeof(*ld));
		ld->num_channels = 2;
		ld->sample_rate = 48000;
		ld->threshold = -6.0f;
		ld->below_threshold = db_to_mul(-6.0f) * 0.9999f;
		ld->attack_gain = limiter_gain_coefficient(48000, 0.001f / 1000.0f);
		ld->release_gain = limiter_gain_coefficient(48000, 60.0f / 1000.0f);
		ld->output_gain = 1.0f;
		ld->slope = 1.0f;

		struct obs_audio_data audio = {0};
		audio.frames = 1024;
		audio.data[0] = (uint8_t *)buf_a[0];
		audio.data[1] = (uint8_t *)buf_a[1];

		fill_signal(buf_a, 2, 1024, 0.5f, 1.0f, 0);
		compressor_filter_audio(cd, &audio);
		fill_signal(buf_a, 2, 1024, 0.5f, 1.0f, 0);
		limiter_filter_audio(ld, &audio);

		/* ~6.4 seconds of silence: exp(-6.4 / 0.06) ~= 4.5e-47 -> hits subnormals without flush */
		for (int blk = 0; blk < 280; ++blk) {
			memset(buf_a[0], 0, 1024 * sizeof(float));
			memset(buf_a[1], 0, 1024 * sizeof(float));
			compressor_filter_audio(cd, &audio);
			limiter_filter_audio(ld, &audio);
		}
		check_msg(fpclassify(cd->envelope) != FP_SUBNORMAL && cd->envelope == 0.0f,
			  "compressor_no_env_subnormal", "compressor envelope decayed into subnormals on silence");
		check_msg(fpclassify(ld->envelope) != FP_SUBNORMAL && ld->envelope == 0.0f, "limiter_no_env_subnormal",
			  "limiter envelope decayed into subnormals on silence");

		bfree(cd->envelope_buf);
		for (size_t c = 0; c < MAX_AUDIO_CHANNELS; ++c)
			bfree(cd->sidechain_buf[c]);
		bfree(cd);
		limiter_destroy(ld);
	}
}

/* ------------------------------------------------------------------------- */
/* 3. Noise Gate, 3-Band EQ, and Gain bit-exact parity                       */

static void test_noise_gate_eq_gain_parity(void)
{
	static float buf_a[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];
	static float buf_b[MAX_AUDIO_CHANNELS][MAX_TEST_FRAMES];

	/* Noise Gate: open, closed, transition, 1ch/2ch/6ch, -0.0f, NaN, Inf */
	const size_t ch_counts[] = {1, 2, 6};
	for (size_t ci = 0; ci < sizeof(ch_counts) / sizeof(ch_counts[0]); ++ci) {
		const size_t ch = ch_counts[ci];
		struct noise_gate_data ng_a = {0};
		ng_a.channels = ch;
		ng_a.sample_rate_i = 1.0f / 48000.0f;
		ng_a.open_threshold = db_to_mul(-26.0f);
		ng_a.close_threshold = db_to_mul(-32.0f);
		ng_a.attack_rate = 1.0f / (0.025f * 48000.0f);
		ng_a.release_rate = 1.0f / (0.150f * 48000.0f);
		ng_a.decay_rate = (ng_a.open_threshold - ng_a.close_threshold) / (48000.0f / 75.0f);
		ng_a.hold_time = 0.010f;
		struct noise_gate_data ng_b = ng_a;

		const float ranges[5][2] = {
			{0.0001f, 0.001f}, {0.01f, 0.2f}, {0.3f, 0.8f}, {0.0001f, 0.001f}, {0.0f, 0.0f},
		};
		for (size_t b = 0; b < 5; ++b) {
			const uint32_t n = (b == 1) ? 517 : 1024;
			fill_signal(buf_a, ch, n, ranges[b][0], ranges[b][1], (uint32_t)(ci * 10 + b));
			if (b == 0)
				buf_a[0][3] = -0.0f;
			if (b == 1) {
				buf_a[0][10] = NAN;
				buf_a[0][20] = INFINITY;
				buf_a[0][30] = -INFINITY;
			}
			memcpy(buf_b, buf_a, sizeof(buf_a));

			struct obs_audio_data audio = {0};
			audio.frames = n;
			float *ref_ptrs[MAX_AUDIO_CHANNELS] = {0};
			for (size_t c = 0; c < ch; ++c) {
				audio.data[c] = (uint8_t *)buf_a[c];
				ref_ptrs[c] = buf_b[c];
			}

			noise_gate_filter_audio(&ng_a, &audio);
			ref_noise_gate_run(&ng_b, ref_ptrs, n);

			bool ok = ng_a.is_open == ng_b.is_open && same_float(ng_a.attenuation, ng_b.attenuation) &&
				  same_float(ng_a.level, ng_b.level) && same_float(ng_a.held_time, ng_b.held_time);
			for (size_t c = 0; c < ch && ok; ++c)
				for (uint32_t i = 0; i < n; ++i)
					if (!same_float(buf_a[c][i], buf_b[c][i])) {
						ok = false;
						break;
					}
			check_msg(ok, "noise_gate_bit_exact_parity", "noise gate output or state differed");
		}
	}

	/* 3-Band EQ: bit-exact parity across multiple blocks and channel counts */
	for (size_t ci = 0; ci < sizeof(ch_counts) / sizeof(ch_counts[0]); ++ci) {
		const size_t ch = ch_counts[ci];
		struct eq_data eq_a = {0};
		eq_a.channels = ch;
		eq_a.lf = 2.0f * sinf((float)(M_PI * 800.0 / 48000.0));
		eq_a.hf = 2.0f * sinf((float)(M_PI * 5000.0 / 48000.0));
		eq_a.low_gain = db_to_mul(4.5f);
		eq_a.mid_gain = db_to_mul(-2.0f);
		eq_a.high_gain = db_to_mul(3.0f);
		struct eq_data eq_b = eq_a;

		for (uint32_t b = 0; b < 4; ++b) {
			const uint32_t n = (b == 1) ? 513 : 1024;
			fill_signal(buf_a, ch, n, 0.1f, 0.7f, b);
			memcpy(buf_b, buf_a, sizeof(buf_a));

			struct obs_audio_data audio = {0};
			audio.frames = n;
			float *ref_ptrs[MAX_AUDIO_CHANNELS] = {0};
			for (size_t c = 0; c < ch; ++c) {
				audio.data[c] = (uint8_t *)buf_a[c];
				ref_ptrs[c] = buf_b[c];
			}

			eq_filter_audio(&eq_a, &audio);
			ref_eq_run(&eq_b, ref_ptrs, n);

			bool ok = memcmp(eq_a.eqs, eq_b.eqs, sizeof(eq_a.eqs)) == 0;
			for (size_t c = 0; c < ch && ok; ++c)
				for (uint32_t i = 0; i < n; ++i)
					if (!same_float(buf_a[c][i], buf_b[c][i])) {
						ok = false;
						break;
					}
			check_msg(ok, "eq_bit_exact_parity", "3-band EQ output or state differed");
		}
	}

	/* Gain filter: unity 0 dB and non-unity gain */
	{
		const float gains[] = {1.0f, 0.25f, 2.5f};
		for (size_t g = 0; g < sizeof(gains) / sizeof(gains[0]); ++g) {
			struct gain_data gf = {0};
			gf.channels = 6;
			gf.multiple = gains[g];
			fill_signal(buf_a, 6, 512, 0.1f, 0.8f, (uint32_t)g);
			memcpy(buf_b, buf_a, sizeof(buf_a));

			struct obs_audio_data audio = {0};
			audio.frames = 512;
			for (size_t c = 0; c < 6; ++c) {
				if (c == 3)
					continue;
				audio.data[c] = (uint8_t *)buf_a[c];
			}
			gain_filter_audio(&gf, &audio);

			bool ok = true;
			for (size_t c = 0; c < 6 && ok; ++c) {
				if (c == 3)
					continue;
				for (uint32_t i = 0; i < 512; ++i) {
					if (!same_float(buf_a[c][i], buf_b[c][i] * gains[g])) {
						ok = false;
						break;
					}
				}
			}
			check_msg(ok, "gain_bit_exact_parity", "gain filter output differed");
		}
	}
}

int main(void)
{
	test_expander_parity_and_edges();
	test_compressor_and_limiter_parity();
	test_noise_gate_eq_gain_parity();
	printf("filters dsp parity: checks=%u failures=%u\n", checks, failures);
	return failures ? 1 : 0;
}
