#include "plugins/obs-filters/build/obs-filters.pch.h"

/* -------------------------------------------------------- */

#define do_log(level, format, ...) \
	blog(level, "[limiter: '%s'] " format, obs_source_get_name(cd->context), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

#ifdef _DEBUG
#define debug(format, ...) do_log(LOG_DEBUG, format, ##__VA_ARGS__)
#else
#define debug(format, ...)
#endif

/* -------------------------------------------------------- */

/* clang-format off */

#define S_FILTER_THRESHOLD              "threshold"
#define S_RELEASE_TIME                  "release_time"

#define MT_ obs_module_text
#define TEXT_THRESHOLD                  MT_("Limiter.Threshold")
#define TEXT_RELEASE_TIME               MT_("Limiter.ReleaseTime")

#define MIN_THRESHOLD_DB                -60.0
#define MAX_THRESHOLD_DB                0.0f
#define MIN_ATK_RLS_MS                  1
#define MAX_RLS_MS                      1000
#define DEFAULT_AUDIO_BUF_MS            10
#define ATK_TIME                        0.001f
#define MS_IN_S                         1000
#define MS_IN_S_F                       ((float)MS_IN_S)

/* clang-format on */

/* -------------------------------------------------------- */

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

/* -------------------------------------------------------- */

static void limiter_resize_env_buffer(struct limiter_data *cd, size_t len)
{
	cd->envelope_buf_len = len;
	cd->envelope_buf = brealloc(cd->envelope_buf, len * sizeof(float));
}

static inline float limiter_gain_coefficient(uint32_t sample_rate, float time)
{
	return (float)exp((double)(-1.0f / ((float)sample_rate * time)));
}

static const char *limiter_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("Limiter");
}

static void limiter_update(void *data, obs_data_t *s)
{
	struct limiter_data *cd = data;

	const uint32_t sample_rate = audio_output_get_sample_rate(obs_get_audio());
	const size_t num_channels = audio_output_get_channels(obs_get_audio());
	float attack_time_ms = ATK_TIME;

	const float release_time_ms = (float)obs_data_get_int(s, S_RELEASE_TIME);
	const float output_gain_db = 0;

	cd->threshold = (float)obs_data_get_double(s, S_FILTER_THRESHOLD);
	cd->below_threshold = db_to_mul(cd->threshold) * 0.9999f;

	cd->attack_gain = limiter_gain_coefficient(sample_rate, attack_time_ms / MS_IN_S_F);
	cd->release_gain = limiter_gain_coefficient(sample_rate, release_time_ms / MS_IN_S_F);
	cd->output_gain = db_to_mul(output_gain_db);
	cd->num_channels = num_channels;
	cd->sample_rate = sample_rate;
	cd->slope = 1.0f;

	size_t sample_len = sample_rate * DEFAULT_AUDIO_BUF_MS / MS_IN_S;
	if (cd->envelope_buf_len == 0)
		limiter_resize_env_buffer(cd, sample_len);
}

static void *limiter_create(obs_data_t *settings, obs_source_t *filter)
{
	struct limiter_data *cd = bzalloc(sizeof(struct limiter_data));
	cd->context = filter;

	limiter_update(cd, settings);
	return cd;
}

static void limiter_destroy(void *data)
{
	struct limiter_data *cd = data;

	bfree(cd->envelope_buf);
	bfree(cd);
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
		if (!ch)
			continue;

		float env = initial_env;
		bool chan_finite = params_finite;
		float chan_max = 0.0f;

		for (uint32_t base = 0; base < num_samples; base += LIMITER_CHUNK_FRAMES) {
			uint32_t chunk = num_samples - base;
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
		memset(envelope_buf, 0, num_samples * sizeof(envelope_buf[0]));

	float last_env = envelope_buf[num_samples - 1];
	if (isfinite(last_env) && last_env >= 0.0f && last_env < LIMITER_SUBNORMAL_FLOOR)
		last_env = 0.0f;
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
		if (chunk > LIMITER_CHUNK_FRAMES)
			chunk = LIMITER_CHUNK_FRAMES;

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

		if (all_unity)
			continue;

		for (size_t c = 0; c < num_channels; ++c) {
			float *dst = samples[c];
			if (!dst)
				continue;
			dst += base;
			for (uint32_t k = 0; k < chunk; ++k)
				dst[k] *= gains[k];
		}
	}
}

static struct obs_audio_data *limiter_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct limiter_data *cd = data;

	const uint32_t num_samples = audio->frames;
	if (num_samples == 0)
		return audio;

	float *samples[MAX_AV_PLANES];
	for (size_t c = 0; c < cd->num_channels; ++c)
		samples[c] = (float *)audio->data[c];
	const float max_env = limiter_analyze_envelope(cd, samples, num_samples);
	/* Every sample stays strictly below threshold with unity output gain:
	 * scaling by 1.0f is a bit-exact no-op (#6571). */
	if (max_env < cd->below_threshold && cd->output_gain == 1.0f)
		return audio;
	limiter_process_compression(cd, samples, num_samples);
	return audio;
}

static void limiter_defaults(obs_data_t *s)
{
	obs_data_set_default_double(s, S_FILTER_THRESHOLD, -6.0);
	obs_data_set_default_int(s, S_RELEASE_TIME, 60);
}

static obs_properties_t *limiter_properties(void *data)
{
	obs_properties_t *props = obs_properties_create();
	obs_property_t *p;

	p = obs_properties_add_float_slider(props, S_FILTER_THRESHOLD, TEXT_THRESHOLD, MIN_THRESHOLD_DB,
					    (double)MAX_THRESHOLD_DB, 0.1);
	obs_property_float_set_suffix(p, " dB");
	p = obs_properties_add_int_slider(props, S_RELEASE_TIME, TEXT_RELEASE_TIME, MIN_ATK_RLS_MS, MAX_RLS_MS, 1);
	obs_property_int_set_suffix(p, " ms");

	UNUSED_PARAMETER(data);
	return props;
}

struct obs_source_info limiter_filter = {
	.id = "limiter_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = limiter_name,
	.create = limiter_create,
	.destroy = limiter_destroy,
	.update = limiter_update,
	.filter_audio = limiter_filter_audio,
	.get_defaults = limiter_defaults,
	.get_properties = limiter_properties,
};

/* File-local macros: keep them out of the next source of a unity build. */
#undef MIN_THRESHOLD_DB
#undef TEXT_RELEASE_TIME
#undef TEXT_THRESHOLD
#undef do_log

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef warn
#undef info
#undef debug
#undef S_FILTER_THRESHOLD
#undef S_RELEASE_TIME
#undef MT_
#undef MAX_THRESHOLD_DB
#undef MIN_ATK_RLS_MS
#undef MAX_RLS_MS
#undef DEFAULT_AUDIO_BUF_MS
#undef ATK_TIME
#undef MS_IN_S
#undef MS_IN_S_F
#undef LIMITER_CHUNK_FRAMES
#undef LIMITER_SUBNORMAL_FLOOR
