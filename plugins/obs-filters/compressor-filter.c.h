#include "plugins/obs-filters/build/obs-filters.pch.h"

/* -------------------------------------------------------- */

#define do_log(level, format, ...) \
	blog(level, "[compressor: '%s'] " format, obs_source_get_name(cd->context), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

#ifdef _DEBUG
#define debug(format, ...) do_log(LOG_DEBUG, format, ##__VA_ARGS__)
#else
#define debug(format, ...)
#endif

/* -------------------------------------------------------- */

/* clang-format off */

#define S_FILTER_RATIO                  "ratio"
#define S_FILTER_THRESHOLD              "threshold"
#define S_ATTACK_TIME                   "attack_time"
#define S_RELEASE_TIME                  "release_time"
#define S_OUTPUT_GAIN                   "output_gain"
#define S_SIDECHAIN_SOURCE              "sidechain_source"

#define MT_ obs_module_text
#define TEXT_RATIO                      MT_("Compressor.Ratio")
#define TEXT_THRESHOLD                  MT_("Compressor.Threshold")
#define TEXT_ATTACK_TIME                MT_("Compressor.AttackTime")
#define TEXT_RELEASE_TIME               MT_("Compressor.ReleaseTime")
#define TEXT_OUTPUT_GAIN                MT_("Compressor.OutputGain")
#define TEXT_SIDECHAIN_SOURCE           MT_("Compressor.SidechainSource")

#define MIN_RATIO                       1.0
#define MAX_RATIO                       32.0
#define MIN_THRESHOLD_DB                -60.0
#define MAX_THRESHOLD_DB                0.0f
#define MIN_OUTPUT_GAIN_DB              -32.0
#define MAX_OUTPUT_GAIN_DB              32.0
#define MIN_ATK_RLS_MS                  1
#define MAX_RLS_MS                      1000
#define MAX_ATK_MS                      500
#define DEFAULT_AUDIO_BUF_MS            10

#define MS_IN_S                         1000
#define MS_IN_S_F                       ((float)MS_IN_S)

/* clang-format on */

/* -------------------------------------------------------- */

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

/* -------------------------------------------------------- */

static inline obs_source_t *get_sidechain(struct compressor_data *cd)
{
	if (cd->weak_sidechain)
		return obs_weak_source_get_source(cd->weak_sidechain);
	return NULL;
}

static inline void get_sidechain_data(struct compressor_data *cd, const uint32_t num_samples)
{
	size_t data_size = cd->envelope_buf_len * sizeof(float);
	if (!data_size)
		return;

	pthread_mutex_lock(&cd->sidechain_mutex);
	if (cd->max_sidechain_frames < num_samples)
		cd->max_sidechain_frames = num_samples;

	if (cd->sidechain_data[0].size < data_size) {
		pthread_mutex_unlock(&cd->sidechain_mutex);
		goto clear;
	}

	for (size_t i = 0; i < cd->num_channels; i++)
		deque_pop_front(&cd->sidechain_data[i], cd->sidechain_buf[i], data_size);

	pthread_mutex_unlock(&cd->sidechain_mutex);
	return;

clear:
	for (size_t i = 0; i < cd->num_channels; i++)
		memset(cd->sidechain_buf[i], 0, data_size);
}

static void compressor_resize_env_buffer(struct compressor_data *cd, size_t len)
{
	cd->envelope_buf_len = len;
	cd->envelope_buf = brealloc(cd->envelope_buf, len * sizeof(float));

	for (size_t i = 0; i < cd->num_channels; i++)
		cd->sidechain_buf[i] = brealloc(cd->sidechain_buf[i], len * sizeof(float));
}

static inline float compressor_gain_coefficient(uint32_t sample_rate, float time)
{
	return (float)exp((double)(-1.0f / ((float)sample_rate * time)));
}

static const char *compressor_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("Compressor");
}

static void sidechain_capture(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted)
{
	struct compressor_data *cd = param;

	UNUSED_PARAMETER(source);

	pthread_mutex_lock(&cd->sidechain_mutex);

	if (cd->max_sidechain_frames < audio_data->frames)
		cd->max_sidechain_frames = audio_data->frames;

	size_t expected_size = cd->max_sidechain_frames * sizeof(float);

	if (!expected_size)
		goto unlock;

	if (cd->sidechain_data[0].size > expected_size * 2) {
		for (size_t i = 0; i < cd->num_channels; i++) {
			deque_pop_front(&cd->sidechain_data[i], NULL, expected_size);
		}
	}

	if (muted) {
		for (size_t i = 0; i < cd->num_channels; i++) {
			deque_push_back_zero(&cd->sidechain_data[i], audio_data->frames * sizeof(float));
		}
	} else {
		for (size_t i = 0; i < cd->num_channels; i++) {
			deque_push_back(&cd->sidechain_data[i], audio_data->data[i],
					audio_data->frames * sizeof(float));
		}
	}

unlock:
	pthread_mutex_unlock(&cd->sidechain_mutex);
}

static void compressor_update(void *data, obs_data_t *s)
{
	struct compressor_data *cd = data;

	const uint32_t sample_rate = audio_output_get_sample_rate(obs_get_audio());
	const size_t num_channels = audio_output_get_channels(obs_get_audio());
	const float attack_time_ms = (float)obs_data_get_int(s, S_ATTACK_TIME);
	const float release_time_ms = (float)obs_data_get_int(s, S_RELEASE_TIME);
	const float output_gain_db = (float)obs_data_get_double(s, S_OUTPUT_GAIN);
	const char *sidechain_name = obs_data_get_string(s, S_SIDECHAIN_SOURCE);

	cd->ratio = (float)obs_data_get_double(s, S_FILTER_RATIO);
	cd->threshold = (float)obs_data_get_double(s, S_FILTER_THRESHOLD);
	cd->below_threshold = db_to_mul(cd->threshold) * 0.9999f;
	cd->attack_gain = compressor_gain_coefficient(sample_rate, attack_time_ms / MS_IN_S_F);
	cd->release_gain = compressor_gain_coefficient(sample_rate, release_time_ms / MS_IN_S_F);
	cd->output_gain = db_to_mul(output_gain_db);
	cd->num_channels = num_channels;
	cd->sample_rate = sample_rate;
	cd->slope = 1.0f - (1.0f / cd->ratio);

	bool valid_sidechain = *sidechain_name && strcmp(sidechain_name, "none") != 0;
	obs_weak_source_t *old_weak_sidechain = NULL;

	pthread_mutex_lock(&cd->sidechain_update_mutex);

	if (!valid_sidechain) {
		if (cd->weak_sidechain) {
			old_weak_sidechain = cd->weak_sidechain;
			cd->weak_sidechain = NULL;
			os_atomic_set_bool(&cd->has_sidechain, false);
		}

		bfree(cd->sidechain_name);
		cd->sidechain_name = NULL;

	} else {
		if (!cd->sidechain_name || strcmp(cd->sidechain_name, sidechain_name) != 0) {
			if (cd->weak_sidechain) {
				old_weak_sidechain = cd->weak_sidechain;
				cd->weak_sidechain = NULL;
				os_atomic_set_bool(&cd->has_sidechain, false);
			}

			bfree(cd->sidechain_name);
			cd->sidechain_name = bstrdup(sidechain_name);
			cd->sidechain_check_time = os_gettime_ns() - 3000000000;
		}
	}

	pthread_mutex_unlock(&cd->sidechain_update_mutex);

	if (old_weak_sidechain) {
		obs_source_t *old_sidechain = obs_weak_source_get_source(old_weak_sidechain);

		if (old_sidechain) {
			obs_source_remove_audio_capture_callback(old_sidechain, sidechain_capture, cd);
			obs_source_release(old_sidechain);
		}

		obs_weak_source_release(old_weak_sidechain);
	}

	size_t sample_len = sample_rate * DEFAULT_AUDIO_BUF_MS / MS_IN_S;
	if (cd->envelope_buf_len == 0)
		compressor_resize_env_buffer(cd, sample_len);
}

static void *compressor_create(obs_data_t *settings, obs_source_t *filter)
{
	struct compressor_data *cd = bzalloc(sizeof(struct compressor_data));
	cd->context = filter;

	if (pthread_mutex_init(&cd->sidechain_mutex, NULL) != 0) {
		blog(LOG_ERROR, "Failed to create mutex");
		bfree(cd);
		return NULL;
	}

	if (pthread_mutex_init(&cd->sidechain_update_mutex, NULL) != 0) {
		pthread_mutex_destroy(&cd->sidechain_mutex);
		blog(LOG_ERROR, "Failed to create mutex");
		bfree(cd);
		return NULL;
	}

	compressor_update(cd, settings);
	return cd;
}

static void compressor_destroy(void *data)
{
	struct compressor_data *cd = data;

	if (cd->weak_sidechain) {
		obs_source_t *sidechain = get_sidechain(cd);
		if (sidechain) {
			obs_source_remove_audio_capture_callback(sidechain, sidechain_capture, cd);
			obs_source_release(sidechain);
		}

		obs_weak_source_release(cd->weak_sidechain);
	}

	for (size_t i = 0; i < MAX_AUDIO_CHANNELS; i++) {
		deque_free(&cd->sidechain_data[i]);
		bfree(cd->sidechain_buf[i]);
	}
	pthread_mutex_destroy(&cd->sidechain_mutex);
	pthread_mutex_destroy(&cd->sidechain_update_mutex);

	bfree(cd->sidechain_name);
	bfree(cd->envelope_buf);
	bfree(cd);
}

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
		if (!ch)
			continue;

		float env = initial_env;
		bool chan_finite = params_finite;
		float chan_max = 0.0f;

		for (uint32_t base = 0; base < num_samples; base += COMPRESSOR_CHUNK_FRAMES) {
			uint32_t chunk = num_samples - base;
			if (chunk > COMPRESSOR_CHUNK_FRAMES)
				chunk = COMPRESSOR_CHUNK_FRAMES;
			const float *src = ch + base;
			float *dst = envelope_buf + base;

			if (chan_finite) {
				const float env_before = env;
				if (env < COMPRESSOR_SUBNORMAL_FLOOR)
					env = 0.0f;

				if (!initialized) {
					for (uint32_t k = 0; k < chunk; ++k) {
						const float env_in = fabsf(src[k]);
						const float g = (env < env_in) ? attack_gain : release_gain;
						env = env_in + g * (env - env_in);
						dst[k] = env;
						chan_max = compressor_maxf(chan_max, env);
					}
					if (isfinite(env)) {
						if (env < COMPRESSOR_SUBNORMAL_FLOOR)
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
							const float merged = compressor_maxf(dst[k], chan_env[k]);
							dst[k] = merged;
							chan_max = compressor_maxf(chan_max, merged);
						}
						if (env < COMPRESSOR_SUBNORMAL_FLOOR)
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
	if (isfinite(last_env) && last_env >= 0.0f && last_env < COMPRESSOR_SUBNORMAL_FLOOR)
		last_env = 0.0f;
	cd->envelope = last_env;
	return max_env;
}

static float compressor_analyze_envelope(struct compressor_data *cd, float **samples, const uint32_t num_samples)
{
	if (cd->envelope_buf_len < num_samples) {
		compressor_resize_env_buffer(cd, num_samples);
	}

	return compressor_analyze_channels(cd, samples, num_samples);
}

static float analyze_sidechain(struct compressor_data *cd, const uint32_t num_samples)
{
	if (cd->envelope_buf_len < num_samples) {
		compressor_resize_env_buffer(cd, num_samples);
	}

	get_sidechain_data(cd, num_samples);

	return compressor_analyze_channels(cd, cd->sidechain_buf, num_samples);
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
		if (output_gain == 1.0f)
			return;
		for (size_t c = 0; c < num_channels; ++c) {
			float *dst = samples[c];
			if (!dst)
				continue;
			for (size_t i = 0; i < num_samples; ++i)
				dst[i] *= output_gain;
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
		if (chunk > COMPRESSOR_CHUNK_FRAMES)
			chunk = COMPRESSOR_CHUNK_FRAMES;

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

static void compressor_tick(void *data, float seconds)
{
	struct compressor_data *cd = data;
	char *new_name = NULL;

	pthread_mutex_lock(&cd->sidechain_update_mutex);

	if (cd->sidechain_name && !cd->weak_sidechain) {
		uint64_t t = os_gettime_ns();

		if (t - cd->sidechain_check_time > 3000000000) {
			new_name = bstrdup(cd->sidechain_name);
			cd->sidechain_check_time = t;
		}
	}

	pthread_mutex_unlock(&cd->sidechain_update_mutex);

	if (new_name) {
		obs_source_t *sidechain = *new_name ? obs_get_source_by_name(new_name) : NULL;
		obs_weak_source_t *weak_sidechain = sidechain ? obs_source_get_weak_source(sidechain) : NULL;

		pthread_mutex_lock(&cd->sidechain_update_mutex);

		if (cd->sidechain_name && strcmp(cd->sidechain_name, new_name) == 0) {
			cd->weak_sidechain = weak_sidechain;
			os_atomic_set_bool(&cd->has_sidechain, weak_sidechain != NULL);
			weak_sidechain = NULL;
		}

		pthread_mutex_unlock(&cd->sidechain_update_mutex);

		if (sidechain) {
			obs_source_add_audio_capture_callback(sidechain, sidechain_capture, cd);

			obs_weak_source_release(weak_sidechain);
			obs_source_release(sidechain);
		}

		bfree(new_name);
	}

	UNUSED_PARAMETER(seconds);
}

static struct obs_audio_data *compressor_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct compressor_data *cd = data;

	const uint32_t num_samples = audio->frames;
	if (num_samples == 0)
		return audio;

	float *samples[MAX_AV_PLANES];
	for (size_t c = 0; c < cd->num_channels; ++c)
		samples[c] = (float *)audio->data[c];

	obs_weak_source_t *weak_sidechain = NULL;
	if (os_atomic_load_bool(&cd->has_sidechain)) {
		pthread_mutex_lock(&cd->sidechain_update_mutex);
		weak_sidechain = cd->weak_sidechain;
		pthread_mutex_unlock(&cd->sidechain_update_mutex);
	}

	const float max_env = weak_sidechain ? analyze_sidechain(cd, num_samples)
					     : compressor_analyze_envelope(cd, samples, num_samples);

	/* Every sample stays strictly below threshold with unity output gain:
	 * scaling by 1.0f is a bit-exact no-op (#6571). */
	if (max_env < cd->below_threshold && cd->output_gain == 1.0f)
		return audio;

	process_compression(cd, samples, num_samples);
	return audio;
}

static void compressor_defaults(obs_data_t *s)
{
	obs_data_set_default_double(s, S_FILTER_RATIO, 10.0);
	obs_data_set_default_double(s, S_FILTER_THRESHOLD, -18.0);
	obs_data_set_default_int(s, S_ATTACK_TIME, 6);
	obs_data_set_default_int(s, S_RELEASE_TIME, 60);
	obs_data_set_default_double(s, S_OUTPUT_GAIN, 0.0);
	obs_data_set_default_string(s, S_SIDECHAIN_SOURCE, "none");
}

struct sidechain_prop_info {
	obs_property_t *sources;
	obs_source_t *parent;
};

static bool add_sources(void *data, obs_source_t *source)
{
	struct sidechain_prop_info *info = data;
	uint32_t caps = obs_source_get_output_flags(source);

	if (source == info->parent)
		return true;
	if ((caps & OBS_SOURCE_AUDIO) == 0)
		return true;

	const char *name = obs_source_get_name(source);
	obs_property_list_add_string(info->sources, name, name);
	return true;
}

static obs_properties_t *compressor_properties(void *data)
{
	struct compressor_data *cd = data;
	obs_properties_t *props = obs_properties_create();
	obs_source_t *parent = NULL;
	obs_property_t *p;

	if (cd)
		parent = obs_filter_get_parent(cd->context);

	p = obs_properties_add_float_slider(props, S_FILTER_RATIO, TEXT_RATIO, MIN_RATIO, MAX_RATIO, 0.5);
	obs_property_float_set_suffix(p, ":1");
	p = obs_properties_add_float_slider(props, S_FILTER_THRESHOLD, TEXT_THRESHOLD, MIN_THRESHOLD_DB,
					    (double)MAX_THRESHOLD_DB, 0.1);
	obs_property_float_set_suffix(p, " dB");
	p = obs_properties_add_int_slider(props, S_ATTACK_TIME, TEXT_ATTACK_TIME, MIN_ATK_RLS_MS, MAX_ATK_MS, 1);
	obs_property_int_set_suffix(p, " ms");
	p = obs_properties_add_int_slider(props, S_RELEASE_TIME, TEXT_RELEASE_TIME, MIN_ATK_RLS_MS, MAX_RLS_MS, 1);
	obs_property_int_set_suffix(p, " ms");
	p = obs_properties_add_float_slider(props, S_OUTPUT_GAIN, TEXT_OUTPUT_GAIN, MIN_OUTPUT_GAIN_DB,
					    MAX_OUTPUT_GAIN_DB, 0.1);
	obs_property_float_set_suffix(p, " dB");

	obs_property_t *sources = obs_properties_add_list(props, S_SIDECHAIN_SOURCE, TEXT_SIDECHAIN_SOURCE,
							  OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);

	obs_property_list_add_string(sources, obs_module_text("None"), "none");

	struct sidechain_prop_info info = {sources, parent};
	obs_enum_sources(add_sources, &info);

	return props;
}

struct obs_source_info compressor_filter = {
	.id = "compressor_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = compressor_name,
	.create = compressor_create,
	.destroy = compressor_destroy,
	.update = compressor_update,
	.filter_audio = compressor_filter_audio,
	.video_tick = compressor_tick,
	.get_defaults = compressor_defaults,
	.get_properties = compressor_properties,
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
#undef S_FILTER_RATIO
#undef S_FILTER_THRESHOLD
#undef S_ATTACK_TIME
#undef S_RELEASE_TIME
#undef S_OUTPUT_GAIN
#undef S_SIDECHAIN_SOURCE
#undef MT_
#undef TEXT_SIDECHAIN_SOURCE
#undef MAX_THRESHOLD_DB
#undef MIN_ATK_RLS_MS
#undef MAX_RLS_MS
#undef DEFAULT_AUDIO_BUF_MS
#undef MS_IN_S
#undef MS_IN_S_F
#undef COMPRESSOR_CHUNK_FRAMES
#undef COMPRESSOR_SUBNORMAL_FLOOR
