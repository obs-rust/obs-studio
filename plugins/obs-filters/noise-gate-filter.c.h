#include "plugins/obs-filters/build/obs-filters.pch.h"

#define do_log(level, format, ...) \
	blog(level, "[noise gate: '%s'] " format, obs_source_get_name(ng->context), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

/* clang-format off */

#define S_OPEN_THRESHOLD               "open_threshold"
#define S_CLOSE_THRESHOLD              "close_threshold"
#define S_ATTACK_TIME                  "attack_time"
#define S_HOLD_TIME                    "hold_time"
#define S_RELEASE_TIME                 "release_time"

#define MT_ obs_module_text
#define TEXT_OPEN_THRESHOLD            MT_("NoiseGate.OpenThreshold")
#define TEXT_CLOSE_THRESHOLD           MT_("NoiseGate.CloseThreshold")
#define TEXT_ATTACK_TIME               MT_("NoiseGate.AttackTime")
#define TEXT_HOLD_TIME                 MT_("NoiseGate.HoldTime")
#define TEXT_RELEASE_TIME              MT_("NoiseGate.ReleaseTime")

/* clang-format on */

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

#define VOL_MIN -96.0
#define VOL_MAX 0.0

static const char *noise_gate_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("NoiseGate");
}

static void noise_gate_destroy(void *data)
{
	struct noise_gate_data *ng = data;
	bfree(ng);
}

static inline float ms_to_secf(int ms)
{
	return (float)ms / 1000.0f;
}

static void noise_gate_update(void *data, obs_data_t *s)
{
	struct noise_gate_data *ng = data;
	float open_threshold_db;
	float close_threshold_db;
	float sample_rate;
	int attack_time_ms;
	int hold_time_ms;
	int release_time_ms;

	open_threshold_db = (float)obs_data_get_double(s, S_OPEN_THRESHOLD);
	close_threshold_db = (float)obs_data_get_double(s, S_CLOSE_THRESHOLD);
	attack_time_ms = (int)obs_data_get_int(s, S_ATTACK_TIME);
	hold_time_ms = (int)obs_data_get_int(s, S_HOLD_TIME);
	release_time_ms = (int)obs_data_get_int(s, S_RELEASE_TIME);
	sample_rate = (float)audio_output_get_sample_rate(obs_get_audio());

	ng->sample_rate_i = 1.0f / sample_rate;
	ng->channels = audio_output_get_channels(obs_get_audio());
	ng->open_threshold = db_to_mul(open_threshold_db);
	ng->close_threshold = db_to_mul(close_threshold_db);
	ng->attack_rate = 1.0f / (ms_to_secf(attack_time_ms) * sample_rate);
	ng->release_rate = 1.0f / (ms_to_secf(release_time_ms) * sample_rate);

	const float threshold_diff = ng->open_threshold - ng->close_threshold;
	const float min_decay_period = (1.0f / 75.0f) * sample_rate;

	ng->decay_rate = threshold_diff / min_decay_period;
	ng->hold_time = ms_to_secf(hold_time_ms);
	ng->is_open = false;
	ng->attenuation = 0.0f;
	ng->level = 0.0f;
	ng->held_time = 0.0f;
}

static void *noise_gate_create(obs_data_t *settings, obs_source_t *filter)
{
	struct noise_gate_data *ng = bzalloc(sizeof(*ng));
	ng->context = filter;
	noise_gate_update(ng, settings);
	return ng;
}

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
	if (channels == 0 || frames == 0)
		return audio;

	float *adata[MAX_AV_PLANES];
	for (size_t c = 0; c < channels; ++c)
		adata[c] = (float *)audio->data[c];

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
			for (size_t j = 1; j < channels; ++j) {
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
			for (size_t j = 1; j < channels; ++j)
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

	ng->is_open = is_open;
	ng->attenuation = attenuation;
	ng->level = level;
	ng->held_time = held_time;

	return audio;
}

static void noise_gate_defaults(obs_data_t *s)
{
	obs_data_set_default_double(s, S_OPEN_THRESHOLD, -26.0);
	obs_data_set_default_double(s, S_CLOSE_THRESHOLD, -32.0);
	obs_data_set_default_int(s, S_ATTACK_TIME, 25);
	obs_data_set_default_int(s, S_HOLD_TIME, 200);
	obs_data_set_default_int(s, S_RELEASE_TIME, 150);
}

static obs_properties_t *noise_gate_properties(void *data)
{
	obs_properties_t *ppts = obs_properties_create();
	obs_property_t *p;

	p = obs_properties_add_float_slider(ppts, S_CLOSE_THRESHOLD, TEXT_CLOSE_THRESHOLD, VOL_MIN, VOL_MAX, 1.0);
	obs_property_float_set_suffix(p, " dB");
	p = obs_properties_add_float_slider(ppts, S_OPEN_THRESHOLD, TEXT_OPEN_THRESHOLD, VOL_MIN, VOL_MAX, 1.0);
	obs_property_float_set_suffix(p, " dB");
	p = obs_properties_add_int(ppts, S_ATTACK_TIME, TEXT_ATTACK_TIME, 0, 10000, 1);
	obs_property_int_set_suffix(p, " ms");
	p = obs_properties_add_int(ppts, S_HOLD_TIME, TEXT_HOLD_TIME, 0, 10000, 1);
	obs_property_int_set_suffix(p, " ms");
	p = obs_properties_add_int(ppts, S_RELEASE_TIME, TEXT_RELEASE_TIME, 0, 10000, 1);
	obs_property_int_set_suffix(p, " ms");

	UNUSED_PARAMETER(data);
	return ppts;
}

struct obs_source_info noise_gate_filter = {
	.id = "noise_gate_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = noise_gate_name,
	.create = noise_gate_create,
	.destroy = noise_gate_destroy,
	.update = noise_gate_update,
	.filter_audio = noise_gate_filter_audio,
	.get_defaults = noise_gate_defaults,
	.get_properties = noise_gate_properties,
};

/* File-local macros: keep them out of the next source of a unity build. */
#undef TEXT_ATTACK_TIME
#undef TEXT_RELEASE_TIME
#undef do_log

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef warn
#undef info
#undef S_OPEN_THRESHOLD
#undef S_CLOSE_THRESHOLD
#undef S_ATTACK_TIME
#undef S_HOLD_TIME
#undef S_RELEASE_TIME
#undef MT_
#undef TEXT_OPEN_THRESHOLD
#undef TEXT_CLOSE_THRESHOLD
#undef TEXT_HOLD_TIME
#undef VOL_MIN
#undef VOL_MAX
#undef NOISE_GATE_CHUNK_FRAMES
#undef NOISE_GATE_MAX_FINITE
