#include "plugins/obs-filters/build/obs-filters-noise-suppress.pch.h"

/* -------------------------------------------------------- */

#define do_log(level, format, ...) \
	blog(level, "[noise suppress: '%s'] " format, obs_source_get_name(ng->context), ##__VA_ARGS__)

#define warn(format, ...) do_log(LOG_WARNING, format, ##__VA_ARGS__)
#define info(format, ...) do_log(LOG_INFO, format, ##__VA_ARGS__)

#ifdef _DEBUG
#define debug(format, ...) do_log(LOG_DEBUG, format, ##__VA_ARGS__)
#else
#define debug(format, ...)
#endif

/* -------------------------------------------------------- */

#define S_SUPPRESS_LEVEL "suppress_level"
#define S_METHOD "method"
#define S_METHOD_SPEEX "speex"
#define S_METHOD_RNN "rnnoise"

#define MT_ obs_module_text
#define TEXT_SUPPRESS_LEVEL MT_("NoiseSuppress.SuppressLevel")
#define TEXT_NVAFX_INTENSITY MT_("NoiseSuppress.Intensity")
#define TEXT_METHOD MT_("NoiseSuppress.Method")
#define TEXT_METHOD_SPEEX MT_("NoiseSuppress.Method.Speex")
#define TEXT_METHOD_RNN MT_("NoiseSuppress.Method.RNNoise")

#define MAX_PREPROC_CHANNELS 8

/* RNNoise constants, these can't be changed */
#define RNNOISE_SAMPLE_RATE 48000
#define RNNOISE_FRAME_SIZE 480

/* If the following constant changes, RNNoise breaks */
#define BUFFER_SIZE_MSEC 10

#ifdef OBS_BUNDLED_RNNOISE
void obs_rnnoise_copy_history(DenoiseState *dst, const DenoiseState *src);
#endif

/* -------------------------------------------------------- */

struct noise_suppress_data {
	obs_source_t *context;
	int suppress_level;

	uint64_t last_timestamp;
	uint64_t latency;

	size_t frames;
	size_t channels;

	struct deque info_buffer;
	struct deque input_buffers[MAX_PREPROC_CHANNELS];
	struct deque output_buffers[MAX_PREPROC_CHANNELS];

	/* Written by the update once the backend it selects is complete, read by
	 * the audio thread. A backend that was created stays until the filter
	 * is destroyed (#6571). */
	volatile bool use_rnnoise;
	bool has_mono_src;
	volatile bool reinit_done;
#ifdef LIBSPEEXDSP_ENABLED
	/* Speex preprocessor state */
	SpeexPreprocessState *spx_states[MAX_PREPROC_CHANNELS];
	int applied_suppress_level;
	bool suppress_level_set;
#endif

#ifdef LIBRNNOISE_ENABLED
	/* RNNoise state */
	DenoiseState *rnn_states[MAX_PREPROC_CHANNELS];
#ifdef OBS_BUNDLED_RNNOISE
	bool rnn_independent;
#endif

	/* Resampler */
	audio_resampler_t *rnn_resampler;
	audio_resampler_t *rnn_resampler_back;
#endif
	/* PCM buffers */
	float *copy_buffers[MAX_PREPROC_CHANNELS];
#ifdef LIBSPEEXDSP_ENABLED
	spx_int16_t *spx_segment_buffers[MAX_PREPROC_CHANNELS];
#endif
#ifdef LIBRNNOISE_ENABLED
	float *rnn_segment_buffers[MAX_PREPROC_CHANNELS];
#endif
	/* output data */
	struct obs_audio_data output_audio;
	DARRAY(float) output_data;
};

/* -------------------------------------------------------- */

#define SUP_MIN -60
#define SUP_MAX 0

#ifdef LIBSPEEXDSP_ENABLED
static const float c_32_to_16 = (float)INT16_MAX;
static const float c_16_to_32 = ((float)INT16_MAX + 1.0f);
#endif

/* -------------------------------------------------------- */

static const char *noise_suppress_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return obs_module_text("NoiseSuppress");
}

static void noise_suppress_destroy(void *data)
{
	struct noise_suppress_data *ng = data;

	for (size_t i = 0; i < ng->channels; i++) {
#ifdef LIBSPEEXDSP_ENABLED
		if (ng->spx_states[i])
			speex_preprocess_state_destroy(ng->spx_states[i]);
#endif
#ifdef LIBRNNOISE_ENABLED
		if (ng->rnn_states[i])
			rnnoise_destroy(ng->rnn_states[i]);
#endif
		deque_free(&ng->input_buffers[i]);
		deque_free(&ng->output_buffers[i]);
	}

#ifdef LIBSPEEXDSP_ENABLED
	bfree(ng->spx_segment_buffers[0]);
#endif
#ifdef LIBRNNOISE_ENABLED
	bfree(ng->rnn_segment_buffers[0]);

	if (ng->rnn_resampler) {
		audio_resampler_destroy(ng->rnn_resampler);
		audio_resampler_destroy(ng->rnn_resampler_back);
	}
#endif
	bfree(ng->copy_buffers[0]);
	deque_free(&ng->info_buffer);
	da_free(ng->output_data);
	bfree(ng);
}

static inline enum speaker_layout convert_speaker_layout(uint8_t channels)
{
	switch (channels) {
	case 0:
		return SPEAKERS_UNKNOWN;
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	case 8:
		return SPEAKERS_7POINT1;
	default:
		return SPEAKERS_UNKNOWN;
	}
}

/* The buffers both backends use. */
static void create_buffers(struct noise_suppress_data *ng)
{
	if (ng->copy_buffers[0])
		return;

	ng->copy_buffers[0] = bmalloc(ng->frames * ng->channels * sizeof(float));
	for (size_t c = 1; c < ng->channels; ++c)
		ng->copy_buffers[c] = ng->copy_buffers[c - 1] + ng->frames;

	for (size_t c = 0; c < ng->channels; c++) {
		deque_reserve(&ng->input_buffers[c], ng->frames * sizeof(float));
		deque_reserve(&ng->output_buffers[c], ng->frames * sizeof(float));
	}
}

/* One state for each channel */
static void create_speexdsp(struct noise_suppress_data *ng, uint32_t sample_rate)
{
#ifdef LIBSPEEXDSP_ENABLED
	if (ng->spx_states[0])
		return;

	if (!ng->spx_segment_buffers[0])
		ng->spx_segment_buffers[0] = bmalloc(ng->frames * ng->channels * sizeof(spx_int16_t));
	for (size_t c = 1; c < ng->channels; ++c)
		ng->spx_segment_buffers[c] = ng->spx_segment_buffers[c - 1] + ng->frames;

	for (size_t c = 0; c < ng->channels; c++)
		ng->spx_states[c] = speex_preprocess_state_init((int)ng->frames, (int)sample_rate);
#else
	UNUSED_PARAMETER(ng);
	UNUSED_PARAMETER(sample_rate);
#endif
}

/* One state for each channel */
static void create_rnnoise(struct noise_suppress_data *ng, uint32_t sample_rate)
{
#ifdef LIBRNNOISE_ENABLED
	if (ng->rnn_states[0])
		return;

	if (!ng->rnn_segment_buffers[0])
		ng->rnn_segment_buffers[0] = bmalloc(RNNOISE_FRAME_SIZE * ng->channels * sizeof(float));
	for (size_t c = 1; c < ng->channels; ++c)
		ng->rnn_segment_buffers[c] = ng->rnn_segment_buffers[c - 1] + RNNOISE_FRAME_SIZE;

	if (sample_rate != RNNOISE_SAMPLE_RATE && !ng->rnn_resampler) {
		struct resample_info src, dst;
		src.samples_per_sec = sample_rate;
		src.format = AUDIO_FORMAT_FLOAT_PLANAR;
		src.speakers = convert_speaker_layout((uint8_t)ng->channels);

		dst.samples_per_sec = RNNOISE_SAMPLE_RATE;
		dst.format = AUDIO_FORMAT_FLOAT_PLANAR;
		dst.speakers = convert_speaker_layout((uint8_t)ng->channels);

		ng->rnn_resampler = audio_resampler_create(&dst, &src);
		ng->rnn_resampler_back = audio_resampler_create(&src, &dst);
	}

	for (size_t c = 0; c < ng->channels; c++)
		ng->rnn_states[c] = rnnoise_create(NULL);
#else
	UNUSED_PARAMETER(ng);
	UNUSED_PARAMETER(sample_rate);
#endif
}

static void noise_suppress_update(void *data, obs_data_t *s)
{
	struct noise_suppress_data *ng = data;

	uint32_t sample_rate = audio_output_get_sample_rate(obs_get_audio());
	size_t channels = audio_output_get_channels(obs_get_audio());
	size_t frames = (size_t)sample_rate / (1000 / BUFFER_SIZE_MSEC);
	const char *method = obs_data_get_string(s, S_METHOD);
	const bool use_rnnoise = strcmp(method, S_METHOD_RNN) == 0;

	ng->suppress_level = (int)obs_data_get_int(s, S_SUPPRESS_LEVEL);
	ng->latency = 1000000000LL / (1000 / BUFFER_SIZE_MSEC);

	/* Process 10 millisecond segments to keep latency low. */
	/* Also RNNoise only supports buffers of this exact size. */
	ng->frames = frames;
	ng->channels = channels;

	create_buffers(ng);
	if (use_rnnoise)
		create_rnnoise(ng, sample_rate);
	else
		create_speexdsp(ng, sample_rate);

	/* The audio thread may be filtering: it sees the change only now. */
	os_atomic_set_bool(&ng->use_rnnoise, use_rnnoise);
}

static void *noise_suppress_create(obs_data_t *settings, obs_source_t *filter)
{
	struct noise_suppress_data *ng = bzalloc(sizeof(struct noise_suppress_data));

	ng->context = filter;
	noise_suppress_update(ng, settings);
	return ng;
}

static inline void process_speexdsp(struct noise_suppress_data *ng)
{
#ifdef LIBSPEEXDSP_ENABLED
	/* Keep control calls on the audio thread and retry a failed update. */
	int level = ng->suppress_level;
	if (!ng->suppress_level_set || ng->applied_suppress_level != level) {
		bool applied = true;
		for (size_t i = 0; i < ng->channels; i++)
			if (speex_preprocess_ctl(ng->spx_states[i], SPEEX_PREPROCESS_SET_NOISE_SUPPRESS, &level))
				applied = false;
		ng->applied_suppress_level = level;
		ng->suppress_level_set = applied;
	}

	/* Convert to 16bit */
	for (size_t i = 0; i < ng->channels; i++)
		for (size_t j = 0; j < ng->frames; j++) {
			float s = ng->copy_buffers[i][j];
			if (s > 1.0f)
				s = 1.0f;
			else if (s < -1.0f)
				s = -1.0f;
			ng->spx_segment_buffers[i][j] = (spx_int16_t)(s * c_32_to_16);
		}

	/* Execute */
	for (size_t i = 0; i < ng->channels; i++)
		speex_preprocess_run(ng->spx_states[i], ng->spx_segment_buffers[i]);

	/* Convert back to 32bit */
	for (size_t i = 0; i < ng->channels; i++)
		for (size_t j = 0; j < ng->frames; j++)
			ng->copy_buffers[i][j] = (float)ng->spx_segment_buffers[i][j] / c_16_to_32;
#else
	UNUSED_PARAMETER(ng);
#endif
}

static inline void process_rnnoise(struct noise_suppress_data *ng)
{
#ifdef LIBRNNOISE_ENABLED
	/* Adjust signal level to what RNNoise expects, resample if necessary */
	if (ng->rnn_resampler) {
		float *output[MAX_PREPROC_CHANNELS];
		uint32_t out_frames;
		uint64_t ts_offset;
		audio_resampler_resample(ng->rnn_resampler, (uint8_t **)output, &out_frames, &ts_offset,
					 (const uint8_t **)(void *)ng->copy_buffers, (uint32_t)ng->frames);

		for (size_t i = 0; i < ng->channels; i++) {
			for (ssize_t j = 0, k = (ssize_t)out_frames - RNNOISE_FRAME_SIZE; j < RNNOISE_FRAME_SIZE;
			     ++j, ++k) {
				if (k >= 0) {
					ng->rnn_segment_buffers[i][j] = output[i][k] * 32768.0f;
				} else {
					ng->rnn_segment_buffers[i][j] = 0;
				}
			}
		}
	} else {
		for (size_t i = 0; i < ng->channels; i++) {
			for (size_t j = 0; j < RNNOISE_FRAME_SIZE; ++j) {
				ng->rnn_segment_buffers[i][j] = ng->copy_buffers[i][j] * 32768.0f;
			}
		}
	}

	/* Compare the actual segment after buffering and resampling. A later
	 * match cannot undo different histories. External RNNoise and Speex
	 * expose no state copy operation, so retain both histories there. */
	size_t channels = ng->channels;
#ifdef OBS_BUNDLED_RNNOISE
	const size_t bytes = RNNOISE_FRAME_SIZE * sizeof(float);
	if (channels == 2 && !ng->rnn_independent) {
		if (ng->has_mono_src && !memcmp(ng->rnn_segment_buffers[0], ng->rnn_segment_buffers[1], bytes)) {
			channels = 1;
		} else {
			obs_rnnoise_copy_history(ng->rnn_states[1], ng->rnn_states[0]);
			ng->rnn_independent = true;
		}
	}
#endif
	for (size_t i = 0; i < channels; i++) {
		rnnoise_process_frame(ng->rnn_states[i], ng->rnn_segment_buffers[i], ng->rnn_segment_buffers[i]);
	}
#ifdef OBS_BUNDLED_RNNOISE
	if (channels < ng->channels)
		memcpy(ng->rnn_segment_buffers[1], ng->rnn_segment_buffers[0], bytes);
#endif

	/* Revert signal level adjustment, resample back if necessary */
	if (ng->rnn_resampler) {
		float *output[MAX_PREPROC_CHANNELS];
		uint32_t out_frames;
		uint64_t ts_offset;
		audio_resampler_resample(ng->rnn_resampler_back, (uint8_t **)output, &out_frames, &ts_offset,
					 (const uint8_t **)(void *)ng->rnn_segment_buffers, RNNOISE_FRAME_SIZE);

		for (size_t i = 0; i < ng->channels; i++) {
			for (ssize_t j = 0, k = (ssize_t)out_frames - (ssize_t)ng->frames; j < (ssize_t)ng->frames;
			     ++j, ++k) {
				if (k >= 0) {
					ng->copy_buffers[i][j] = output[i][k] / 32768.0f;
				} else {
					ng->copy_buffers[i][j] = 0;
				}
			}
		}
	} else {
		for (size_t i = 0; i < ng->channels; i++) {
			for (size_t j = 0; j < RNNOISE_FRAME_SIZE; ++j) {
				ng->copy_buffers[i][j] = ng->rnn_segment_buffers[i][j] / 32768.0f;
			}
		}
	}
#else
	UNUSED_PARAMETER(ng);
#endif
}

static inline void process(struct noise_suppress_data *ng, bool use_rnnoise)
{
	/* Pop from input deque */
	for (size_t i = 0; i < ng->channels; i++)
		deque_pop_front(&ng->input_buffers[i], ng->copy_buffers[i], ng->frames * sizeof(float));

	if (use_rnnoise) {
		process_rnnoise(ng);
	} else {
		process_speexdsp(ng);
	}

	/* Push to output deque */
	for (size_t i = 0; i < ng->channels; i++)
		deque_push_back(&ng->output_buffers[i], ng->copy_buffers[i], ng->frames * sizeof(float));
}

struct ng_audio_info {
	uint32_t frames;
	uint64_t timestamp;
};

static inline void clear_deque(struct deque *buf)
{
	deque_pop_front(buf, NULL, buf->size);
}

static void reset_data(struct noise_suppress_data *ng)
{
	for (size_t i = 0; i < ng->channels; i++) {
		clear_deque(&ng->input_buffers[i]);
		clear_deque(&ng->output_buffers[i]);
	}

	clear_deque(&ng->info_buffer);
}

/* A method whose library is not compiled in passes the audio through. */
static inline bool backend_ready(const struct noise_suppress_data *ng, bool use_rnnoise)
{
#ifdef LIBSPEEXDSP_ENABLED
	if (!use_rnnoise)
		return ng->spx_states[0] != NULL;
#endif
#ifdef LIBRNNOISE_ENABLED
	if (use_rnnoise)
		return ng->rnn_states[0] != NULL;
#endif
	UNUSED_PARAMETER(use_rnnoise);
	return ng->copy_buffers[0] != NULL;
}

static struct obs_audio_data *noise_suppress_filter_audio(void *data, struct obs_audio_data *audio)
{
	struct noise_suppress_data *ng = data;
	struct ng_audio_info info;
	size_t segment_size = ng->frames * sizeof(float);
	size_t out_size;
	/* one method for the whole packet */
	const bool use_rnnoise = os_atomic_load_bool(&ng->use_rnnoise);
#ifdef OBS_BUNDLED_RNNOISE
	ng->has_mono_src = use_rnnoise && !ng->rnn_independent && ng->channels == 2 &&
			   obs_source_get_speaker_layout(obs_filter_get_parent(ng->context)) == SPEAKERS_MONO;
#endif
	if (!backend_ready(ng, use_rnnoise))
		return audio;

	/* -----------------------------------------------
	 * if timestamp has dramatically changed, consider it a new stream of
	 * audio data.  clear all circular buffers to prevent old audio data
	 * from being processed as part of the new data. */
	if (ng->last_timestamp) {
		int64_t diff = llabs((int64_t)ng->last_timestamp - (int64_t)audio->timestamp);

		if (diff > 1000000000LL)
			reset_data(ng);
	}

	ng->last_timestamp = audio->timestamp;

	/* -----------------------------------------------
	 * push audio packet info (timestamp/frame count) to info deque */
	info.frames = audio->frames;
	info.timestamp = audio->timestamp;
	deque_push_back(&ng->info_buffer, &info, sizeof(info));

	/* -----------------------------------------------
	 * push back current audio data to input deque */
	for (size_t i = 0; i < ng->channels; i++)
		deque_push_back(&ng->input_buffers[i], audio->data[i], audio->frames * sizeof(float));

	/* -----------------------------------------------
	 * pop/process each 10ms segments, push back to output deque */
	while (ng->input_buffers[0].size >= segment_size)
		process(ng, use_rnnoise);

	/* -----------------------------------------------
	 * peek front of info deque, check to see if we have enough to
	 * pop the expected packet size, if not, return null */
	memset(&info, 0, sizeof(info));
	deque_peek_front(&ng->info_buffer, &info, sizeof(info));
	out_size = info.frames * sizeof(float);

	if (ng->output_buffers[0].size < out_size)
		return NULL;

	/* -----------------------------------------------
	 * if there's enough audio data buffered in the output deque,
	 * pop and return a packet */
	deque_pop_front(&ng->info_buffer, NULL, sizeof(info));
	/* out_size is in bytes; output_data holds floats (#6571). Each channel
	 * starts at a multiple of 8 floats, 32 bytes, like a buffer of its own:
	 * the volume meter shows 0 dB for a channel that is not at a 16-byte
	 * boundary (#7663). */
	const size_t channel_floats = (out_size / sizeof(float) + 7) & ~(size_t)7;
	da_resize(ng->output_data, channel_floats * ng->channels);

	for (size_t i = 0; i < ng->channels; i++) {
		ng->output_audio.data[i] = (uint8_t *)&ng->output_data.array[i * channel_floats];

		deque_pop_front(&ng->output_buffers[i], ng->output_audio.data[i], out_size);
	}

	ng->output_audio.frames = info.frames;
	ng->output_audio.timestamp = info.timestamp - ng->latency;
	return &ng->output_audio;
}

static bool noise_suppress_method_modified(obs_properties_t *props, obs_property_t *property, obs_data_t *settings)
{
	obs_property_t *p_suppress_level = obs_properties_get(props, S_SUPPRESS_LEVEL);

	const char *method = obs_data_get_string(settings, S_METHOD);
	bool enable_level = strcmp(method, S_METHOD_SPEEX) == 0;
	obs_property_set_visible(p_suppress_level, enable_level);

	UNUSED_PARAMETER(property);
	return true;
}

static void noise_suppress_defaults_v1(obs_data_t *s)
{
	obs_data_set_default_int(s, S_SUPPRESS_LEVEL, -30);
#if defined(LIBRNNOISE_ENABLED) && !defined(LIBSPEEXDSP_ENABLED)
	obs_data_set_default_string(s, S_METHOD, S_METHOD_RNN);
#else
	obs_data_set_default_string(s, S_METHOD, S_METHOD_SPEEX);
#endif
}

static void noise_suppress_defaults_v2(obs_data_t *s)
{
	obs_data_set_default_int(s, S_SUPPRESS_LEVEL, -30);
#if defined(LIBRNNOISE_ENABLED)
	obs_data_set_default_string(s, S_METHOD, S_METHOD_RNN);
#else
	obs_data_set_default_string(s, S_METHOD, S_METHOD_SPEEX);
#endif
}

static obs_properties_t *noise_suppress_properties(void *data)
{
	obs_properties_t *ppts = obs_properties_create();
#ifdef LIBNVAFX_ENABLED
	struct noise_suppress_data *ng = (struct noise_suppress_data *)data;
#else
	UNUSED_PARAMETER(data);
#endif

#if defined(LIBRNNOISE_ENABLED) && defined(LIBSPEEXDSP_ENABLED)
	obs_property_t *method =
		obs_properties_add_list(ppts, S_METHOD, TEXT_METHOD, OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
	obs_property_list_add_string(method, TEXT_METHOD_SPEEX, S_METHOD_SPEEX);
	obs_property_list_add_string(method, TEXT_METHOD_RNN, S_METHOD_RNN);
	obs_property_set_modified_callback(method, noise_suppress_method_modified);
#endif

#ifdef LIBSPEEXDSP_ENABLED
	obs_property_t *speex_slider =
		obs_properties_add_int_slider(ppts, S_SUPPRESS_LEVEL, TEXT_SUPPRESS_LEVEL, SUP_MIN, SUP_MAX, 1);
	obs_property_int_set_suffix(speex_slider, " dB");
#endif
	return ppts;
}

struct obs_source_info noise_suppress_filter = {
	.id = "noise_suppress_filter",
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO | OBS_SOURCE_CAP_OBSOLETE,
	.get_name = noise_suppress_name,
	.create = noise_suppress_create,
	.destroy = noise_suppress_destroy,
	.update = noise_suppress_update,
	.filter_audio = noise_suppress_filter_audio,
	.get_defaults = noise_suppress_defaults_v1,
	.get_properties = noise_suppress_properties,
};

struct obs_source_info noise_suppress_filter_v2 = {
	.id = "noise_suppress_filter",
	.version = 2,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = noise_suppress_name,
	.create = noise_suppress_create,
	.destroy = noise_suppress_destroy,
	.update = noise_suppress_update,
	.filter_audio = noise_suppress_filter_audio,
	.get_defaults = noise_suppress_defaults_v2,
	.get_properties = noise_suppress_properties,
};

/* File-local macros: keep them out of the next source of a unity build. */
#undef do_log

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef warn
#undef info
#undef debug
#undef S_SUPPRESS_LEVEL
#undef S_METHOD
#undef S_METHOD_SPEEX
#undef S_METHOD_RNN
#undef MT_
#undef TEXT_SUPPRESS_LEVEL
#undef TEXT_NVAFX_INTENSITY
#undef TEXT_METHOD
#undef TEXT_METHOD_SPEEX
#undef TEXT_METHOD_RNN
#undef MAX_PREPROC_CHANNELS
#undef RNNOISE_SAMPLE_RATE
#undef RNNOISE_FRAME_SIZE
#undef BUFFER_SIZE_MSEC
#undef SUP_MIN
#undef SUP_MAX
