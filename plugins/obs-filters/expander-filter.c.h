#include "plugins/obs-filters/build/obs-filters.pch.h"

/* -------------------------------------------------------- */

#define do_log(level, format, ...) \
	blog(level, "[expander/gate/upward compressor: '%s'] " format, obs_source_get_name(cd->context), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

#ifdef _DEBUG
#define debug(format, ...) do_log(LOG_DEBUG, format, ##__VA_ARGS__)
#else
#define debug(format, ...)
#endif

/* -------------------------------------------------------- */

/* clang-format off */

#define S_RATIO                         "ratio"
#define S_FILTER_THRESHOLD              "threshold"
#define S_ATTACK_TIME                   "attack_time"
#define S_RELEASE_TIME                  "release_time"
#define S_OUTPUT_GAIN                   "output_gain"
#define S_DETECTOR                      "detector"
#define S_PRESETS                       "presets"
#define S_KNEE                          "knee_width"

#define MT_ obs_module_text
#define TEXT_RATIO                      MT_("Expander.Ratio")
#define TEXT_THRESHOLD                  MT_("Expander.Threshold")
#define TEXT_ATTACK_TIME                MT_("Expander.AttackTime")
#define TEXT_RELEASE_TIME               MT_("Expander.ReleaseTime")
#define TEXT_OUTPUT_GAIN                MT_("Expander.OutputGain")
#define TEXT_DETECTOR                   MT_("Expander.Detector")
#define TEXT_PEAK                       MT_("Expander.Peak")
#define TEXT_RMS                        MT_("Expander.RMS")
#define TEXT_PRESETS                    MT_("Expander.Presets")
#define TEXT_PRESETS_EXP                MT_("Expander.Presets.Expander")
#define TEXT_PRESETS_GATE               MT_("Expander.Presets.Gate")
#define TEXT_KNEE                       MT_("Expander.Knee.Width")

#define MIN_RATIO                       1.0f
#define MAX_RATIO                       20.0f
#define MIN_RATIO_UPW                   0.0f
#define MAX_RATIO_UPW                   1.0f
#define MIN_THRESHOLD_DB                -60.0f
#define MAX_THRESHOLD_DB                0.0f
#define MIN_OUTPUT_GAIN_DB              -32.0f
#define MAX_OUTPUT_GAIN_DB              32.0f
#define MIN_ATK_RLS_MS                  1
#define MAX_RLS_MS                      1000
#define MAX_ATK_MS                      100
#define DEFAULT_AUDIO_BUF_MS            10

#define MS_IN_S                         1000
#define MS_IN_S_F                       ((float)MS_IN_S)

/* clang-format on */

/* -------------------------------------------------------- */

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
/* -------------------------------------------------------- */

static inline float gain_coefficient(uint32_t sample_rate, float time)
{
	return expf(-1.0f / ((float)sample_rate * time));
}

static const char *expander_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("Expander");
}

static const char *upward_compressor_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("Upward.Compressor");
}

static void expander_defaults(obs_data_t *s)
{
	const char *presets = obs_data_get_string(s, S_PRESETS);
	bool is_expander_preset = true;
	if (strcmp(presets, "gate") == 0)
		is_expander_preset = false;
	obs_data_set_default_string(s, S_PRESETS, is_expander_preset ? "expander" : "gate");
	obs_data_set_default_double(s, S_RATIO, is_expander_preset ? 2.0 : 10.0);
	obs_data_set_default_double(s, S_FILTER_THRESHOLD, -40.0);
	obs_data_set_default_int(s, S_ATTACK_TIME, 10);
	obs_data_set_default_int(s, S_RELEASE_TIME, is_expander_preset ? 50 : 125);
	obs_data_set_default_double(s, S_OUTPUT_GAIN, 0.0);
	obs_data_set_default_string(s, S_DETECTOR, "RMS");
}

static void upward_compressor_defaults(obs_data_t *s)
{
	obs_data_set_default_double(s, S_RATIO, 0.5);
	obs_data_set_default_double(s, S_FILTER_THRESHOLD, -20.0);
	obs_data_set_default_int(s, S_ATTACK_TIME, 10);
	obs_data_set_default_int(s, S_RELEASE_TIME, 50);
	obs_data_set_default_double(s, S_OUTPUT_GAIN, 0.0);
	obs_data_set_default_string(s, S_DETECTOR, "RMS");
	obs_data_set_default_int(s, S_KNEE, 10);
}

static void expander_update(void *data, obs_data_t *s)
{
	struct expander_data *cd = data;
	if (!cd->is_upwcomp) {
		const char *presets = obs_data_get_string(s, S_PRESETS);
		if (strcmp(presets, "expander") == 0 && cd->is_gate) {
			obs_data_clear(s);
			obs_data_set_string(s, S_PRESETS, "expander");
			expander_defaults(s);
			cd->is_gate = false;
		}
		if (strcmp(presets, "gate") == 0 && !cd->is_gate) {
			obs_data_clear(s);
			obs_data_set_string(s, S_PRESETS, "gate");
			expander_defaults(s);
			cd->is_gate = true;
		}
	}

	const uint32_t sample_rate = audio_output_get_sample_rate(obs_get_audio());
	const size_t num_channels = audio_output_get_channels(obs_get_audio());
	const float attack_time_ms = (float)obs_data_get_int(s, S_ATTACK_TIME);
	const float release_time_ms = (float)obs_data_get_int(s, S_RELEASE_TIME);
	const float output_gain_db = (float)obs_data_get_double(s, S_OUTPUT_GAIN);
	const float knee = cd->is_upwcomp ? (float)obs_data_get_int(s, S_KNEE) : 0.0f;

	cd->ratio = (float)obs_data_get_double(s, S_RATIO);

	cd->threshold = (float)obs_data_get_double(s, S_FILTER_THRESHOLD);
	cd->attack_gain = gain_coefficient(sample_rate, attack_time_ms / MS_IN_S_F);
	cd->release_gain = gain_coefficient(sample_rate, release_time_ms / MS_IN_S_F);
	cd->output_gain = db_to_mul(output_gain_db);
	cd->num_channels = num_channels;
	cd->sample_rate = sample_rate;
	cd->rmscoef_sample_rate = sample_rate;
	cd->rmscoef = sample_rate > 0 ? exp2f(-100.0f / (float)sample_rate) : 0.0f;
	cd->slope = 1.0f - cd->ratio;
	cd->knee = knee;

	const char *detect_mode = obs_data_get_string(s, S_DETECTOR);
	if (strcmp(detect_mode, "RMS") == 0)
		cd->detector = RMS_DETECT;
	if (strcmp(detect_mode, "peak") == 0)
		cd->detector = PEAK_DETECT;
}

static void *compressor_expander_create(obs_data_t *settings, obs_source_t *filter, bool is_compressor)
{
	struct expander_data *cd = bzalloc(sizeof(struct expander_data));
	cd->context = filter;
	for (int i = 0; i < MAX_AUDIO_CHANNELS; i++) {
		cd->runave[i] = 0;
		cd->envelope[i] = 0;
		cd->gain_db_buf[i] = 0;
	}
	cd->is_gate = false;
	const char *presets = obs_data_get_string(settings, S_PRESETS);
	if (strcmp(presets, "gate") == 0)
		cd->is_gate = true;
	cd->is_upwcomp = is_compressor;
	expander_update(cd, settings);
	return cd;
}

static void *expander_create(obs_data_t *settings, obs_source_t *filter)
{
	return compressor_expander_create(settings, filter, false);
}

static void *upward_compressor_create(obs_data_t *settings, obs_source_t *filter)
{
	return compressor_expander_create(settings, filter, true);
}

static void expander_destroy(void *data)
{
	struct expander_data *cd = data;

	for (int i = 0; i < MAX_AUDIO_CHANNELS; i++) {
		bfree(cd->envelope_buf[i]);
		bfree(cd->runaverage[i]);
		bfree(cd->gain_db[i]);
	}
	bfree(cd->env_in);
	bfree(cd);
}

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

static inline void process_sample(size_t idx, float *samples, float *env_buf, float *gain_db, bool is_upwcomp,
				  float channel_gain, float threshold, float slope, float attack_gain,
				  float inv_attack_gain, float release_gain, float inv_release_gain, float output_gain,
				  float knee)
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
		process_sample(k, dst, env_buf, gain_buf, is_upwcomp, channel_gain, threshold, slope, attack_gain,
			       inv_attack_gain, release_gain, inv_release_gain, output_gain, knee);
	}
	*gain_db_io = gain_buf[chunk - 1];
}

static struct obs_audio_data *expander_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct expander_data *cd = data;

	const uint32_t num_samples = audio->frames;
	if (num_samples == 0)
		return audio;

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
		if (!ch)
			continue;

		float ra = cd->runave[chan];
		float env_last = cd->envelope[chan];
		float prev_gain = cd->gain_db_buf[chan];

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

		cd->runave[chan] = ra;
		cd->envelope[chan] = env_last;
		cd->gain_db_buf[chan] = prev_gain;
	}

	return audio;
}

static bool presets_changed(obs_properties_t *props, obs_property_t *prop, obs_data_t *settings)
{
	UNUSED_PARAMETER(props);
	UNUSED_PARAMETER(prop);
	UNUSED_PARAMETER(settings);
	return true;
}

static obs_properties_t *expander_properties(void *data)
{
	struct expander_data *cd = data;
	obs_properties_t *props = obs_properties_create();
	obs_property_t *p;
	if (!cd->is_upwcomp) {
		obs_property_t *presets = obs_properties_add_list(props, S_PRESETS, TEXT_PRESETS, OBS_COMBO_TYPE_LIST,
								  OBS_COMBO_FORMAT_STRING);
		obs_property_list_add_string(presets, TEXT_PRESETS_EXP, "expander");
		obs_property_list_add_string(presets, TEXT_PRESETS_GATE, "gate");
		obs_property_set_modified_callback(presets, presets_changed);
	}

	p = obs_properties_add_float_slider(props, S_RATIO, TEXT_RATIO,
					    (double)(!cd->is_upwcomp ? MIN_RATIO : MIN_RATIO_UPW),
					    (double)(!cd->is_upwcomp ? MAX_RATIO : MAX_RATIO_UPW), 0.1);
	obs_property_float_set_suffix(p, ":1");
	p = obs_properties_add_float_slider(props, S_FILTER_THRESHOLD, TEXT_THRESHOLD, (double)MIN_THRESHOLD_DB,
					    (double)MAX_THRESHOLD_DB, 0.1);
	obs_property_float_set_suffix(p, " dB");
	p = obs_properties_add_int_slider(props, S_ATTACK_TIME, TEXT_ATTACK_TIME, MIN_ATK_RLS_MS, MAX_ATK_MS, 1);
	obs_property_int_set_suffix(p, " ms");
	p = obs_properties_add_int_slider(props, S_RELEASE_TIME, TEXT_RELEASE_TIME, MIN_ATK_RLS_MS, MAX_RLS_MS, 1);
	obs_property_int_set_suffix(p, " ms");
	p = obs_properties_add_float_slider(props, S_OUTPUT_GAIN, TEXT_OUTPUT_GAIN, (double)MIN_OUTPUT_GAIN_DB,
					    (double)MAX_OUTPUT_GAIN_DB, 0.1);
	obs_property_float_set_suffix(p, " dB");
	if (!cd->is_upwcomp) {
		obs_property_t *detect = obs_properties_add_list(props, S_DETECTOR, TEXT_DETECTOR, OBS_COMBO_TYPE_LIST,
								 OBS_COMBO_FORMAT_STRING);
		obs_property_list_add_string(detect, TEXT_RMS, "RMS");
		obs_property_list_add_string(detect, TEXT_PEAK, "peak");
	} else {
		p = obs_properties_add_int_slider(props, S_KNEE, TEXT_KNEE, 0, 20, 1);
		obs_property_float_set_suffix(p, " dB");
	}
	return props;
}

struct obs_source_info expander_filter = {
	.id = "expander_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = expander_name,
	.create = expander_create,
	.destroy = expander_destroy,
	.update = expander_update,
	.filter_audio = expander_filter_audio,
	.get_defaults = expander_defaults,
	.get_properties = expander_properties,
};

struct obs_source_info upward_compressor_filter = {
	.id = "upward_compressor_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = upward_compressor_name,
	.create = upward_compressor_create,
	.destroy = expander_destroy,
	.update = expander_update,
	.filter_audio = expander_filter_audio,
	.get_defaults = upward_compressor_defaults,
	.get_properties = expander_properties,
};

/* File-local macros: keep them out of the next source of a unity build. */
#undef MAX_ATK_MS
#undef MAX_OUTPUT_GAIN_DB
#undef MAX_RATIO
#undef MIN_OUTPUT_GAIN_DB
#undef MIN_RATIO
#undef MIN_THRESHOLD_DB
#undef TEXT_ATTACK_TIME
#undef TEXT_OUTPUT_GAIN
#undef TEXT_RATIO
#undef TEXT_RELEASE_TIME
#undef TEXT_THRESHOLD
#undef do_log

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef warn
#undef info
#undef debug
#undef S_RATIO
#undef S_FILTER_THRESHOLD
#undef S_ATTACK_TIME
#undef S_RELEASE_TIME
#undef S_OUTPUT_GAIN
#undef S_DETECTOR
#undef S_PRESETS
#undef S_KNEE
#undef MT_
#undef TEXT_DETECTOR
#undef TEXT_PEAK
#undef TEXT_RMS
#undef TEXT_PRESETS
#undef TEXT_PRESETS_EXP
#undef TEXT_PRESETS_GATE
#undef TEXT_KNEE
#undef MIN_RATIO_UPW
#undef MAX_RATIO_UPW
#undef MAX_THRESHOLD_DB
#undef MIN_ATK_RLS_MS
#undef MAX_RLS_MS
#undef DEFAULT_AUDIO_BUF_MS
#undef MS_IN_S
#undef MS_IN_S_F
#undef EXPANDER_CHUNK_FRAMES
#undef EXPANDER_SUBNORMAL_FLOOR
#undef EXPANDER_GAIN_ZERO_EPS
