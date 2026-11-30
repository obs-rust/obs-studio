#include "libobs/build/libobs.pch.h"

/* What obs_source_init() stores, reads and calls (the obs-source shim of
 * obs_source_create_internal_init(), #5986): each is one field access, one
 * mutex call, one allocation or one libobs call. The mutex is named by the
 * values of obs-source::source_init::Mutex. */
enum obs_source_init_mutex {
	OBS_SOURCE_INIT_FILTER_MUTEX = 0,
	OBS_SOURCE_INIT_ASYNC_MUTEX = 1,
	OBS_SOURCE_INIT_AUDIO_MUTEX = 2,
	OBS_SOURCE_INIT_AUDIO_BUF_MUTEX = 3,
	OBS_SOURCE_INIT_AUDIO_ACTIONS_MUTEX = 4,
	OBS_SOURCE_INIT_AUDIO_CB_MUTEX = 5,
	OBS_SOURCE_INIT_CAPTION_CB_MUTEX = 6,
	OBS_SOURCE_INIT_MEDIA_ACTIONS_MUTEX = 7,
};

static pthread_mutex_t *obs_source_init_mutex(obs_source_t *source, int mutex)
{
	switch ((enum obs_source_init_mutex)mutex) {
	case OBS_SOURCE_INIT_FILTER_MUTEX:
		return &source->filter_mutex;
	case OBS_SOURCE_INIT_ASYNC_MUTEX:
		return &source->async_mutex;
	case OBS_SOURCE_INIT_AUDIO_MUTEX:
		return &source->audio_mutex;
	case OBS_SOURCE_INIT_AUDIO_BUF_MUTEX:
		return &source->audio_buf_mutex;
	case OBS_SOURCE_INIT_AUDIO_ACTIONS_MUTEX:
		return &source->audio_actions_mutex;
	case OBS_SOURCE_INIT_AUDIO_CB_MUTEX:
		return &source->audio_cb_mutex;
	case OBS_SOURCE_INIT_CAPTION_CB_MUTEX:
		return &source->caption_cb_mutex;
	case OBS_SOURCE_INIT_MEDIA_ACTIONS_MUTEX:
		return &source->media_actions_mutex;
	}
	return NULL;
}

void obs_source_init_set_user_volume(obs_source_t *source, float volume);
void obs_source_init_set_user_volume(obs_source_t *source, float volume)
{
	source->user_volume = volume;
}

void obs_source_init_set_volume(obs_source_t *source, float volume);
void obs_source_init_set_volume(obs_source_t *source, float volume)
{
	source->volume = volume;
}

void obs_source_init_set_sync_offset(obs_source_t *source, int64_t offset);
void obs_source_init_set_sync_offset(obs_source_t *source, int64_t offset)
{
	source->sync_offset = offset;
}

void obs_source_init_set_balance(obs_source_t *source, float balance);
void obs_source_init_set_balance(obs_source_t *source, float balance)
{
	source->balance = balance;
}

void obs_source_init_set_audio_active(obs_source_t *source, bool active);
void obs_source_init_set_audio_active(obs_source_t *source, bool active)
{
	source->audio_active = active;
}

void obs_source_init_mutex_init_value(obs_source_t *source, int mutex);
void obs_source_init_mutex_init_value(obs_source_t *source, int mutex)
{
	pthread_mutex_init_value(obs_source_init_mutex(source, mutex));
}

bool obs_source_init_mutex_init(obs_source_t *source, int mutex);
bool obs_source_init_mutex_init(obs_source_t *source, int mutex)
{
	return pthread_mutex_init(obs_source_init_mutex(source, mutex), NULL) == 0;
}

bool obs_source_init_mutex_init_recursive(obs_source_t *source, int mutex);
bool obs_source_init_mutex_init_recursive(obs_source_t *source, int mutex)
{
	return pthread_mutex_init_recursive(obs_source_init_mutex(source, mutex)) == 0;
}

uint32_t obs_source_init_output_flags(const obs_source_t *source);
uint32_t obs_source_init_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

bool obs_source_init_has_audio_mix(const obs_source_t *source);
bool obs_source_init_has_audio_mix(const obs_source_t *source)
{
	return source->info.audio_mix != NULL;
}

int obs_source_init_type(const obs_source_t *source);
int obs_source_init_type(const obs_source_t *source)
{
	return (int)source->info.type;
}

float *obs_source_init_bzalloc(size_t size);
float *obs_source_init_bzalloc(size_t size)
{
	return bzalloc(size);
}

void obs_source_init_set_output_buf(obs_source_t *source, size_t mix, size_t ch, float *buf);
void obs_source_init_set_output_buf(obs_source_t *source, size_t mix, size_t ch, float *buf)
{
	source->audio_output_buf[mix][ch] = buf;
}

void obs_source_init_set_mix_buf(obs_source_t *source, size_t ch, float *buf);
void obs_source_init_set_mix_buf(obs_source_t *source, size_t ch, float *buf)
{
	source->audio_mix_buf[ch] = buf;
}

bool obs_source_init_transition_init(obs_source_t *source);
bool obs_source_init_transition_init(obs_source_t *source)
{
	return obs_transition_init(source);
}

void obs_source_init_control(obs_source_t *source);
void obs_source_init_control(obs_source_t *source)
{
	obs_context_init_control(&source->context, source, (obs_destroy_cb)obs_source_destroy);
}

void obs_source_init_set_deinterlace_top_first(obs_source_t *source, bool top_first);
void obs_source_init_set_deinterlace_top_first(obs_source_t *source, bool top_first)
{
	source->deinterlace_top_first = top_first;
}

void obs_source_init_set_audio_mixers(obs_source_t *source, uint32_t mixers);
void obs_source_init_set_audio_mixers(obs_source_t *source, uint32_t mixers)
{
	source->audio_mixers = mixers;
}

void obs_source_init_create_private_settings(obs_source_t *source);
void obs_source_init_create_private_settings(obs_source_t *source)
{
	source->private_settings = obs_data_create();
}

_Static_assert(OBS_SOURCE_TYPE_TRANSITION == 2, "obs-source::source_init::OBS_SOURCE_TYPE_TRANSITION");
_Static_assert(OBS_SOURCE_AUDIO == (1 << 1), "obs-source::source_init::OBS_SOURCE_AUDIO");
_Static_assert(OBS_SOURCE_COMPOSITE == (1 << 6), "obs-source::source_init::OBS_SOURCE_COMPOSITE");
_Static_assert(AUDIO_OUTPUT_FRAMES == 1024, "obs-source::source_init::AUDIO_OUTPUT_FRAMES");
_Static_assert(MAX_AUDIO_CHANNELS == 8, "obs-source::source_init::MAX_AUDIO_CHANNELS");
_Static_assert(MAX_AUDIO_MIXES == 6, "obs-source::source_init::MAX_AUDIO_MIXES");
_Static_assert(sizeof(float) == 4, "obs-source::source_init::FLOAT_SIZE");
