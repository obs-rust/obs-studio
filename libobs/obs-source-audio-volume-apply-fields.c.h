#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust obs_source_apply_audio_volume()
 * (obs-internal.h, no EXPORT; obs-source::ffi::source_audio_volume_apply,
 * #5915), each one access of obs-source-audio-volume-apply.c.h: the action
 * queue and its mutex, audio_ts and audio_mixers, whether a custom
 * audio_render is the caller (#3194), the four fields an action sets, the
 * memset of every mix or of one mix and a channel's output buffer. The
 * callers pass a live source; the queue adapters run with
 * audio_actions_mutex held, and an action's index is below the queue's
 * count. */

/* The action types cross as int. */
_Static_assert(AUDIO_ACTION_VOL == 0, "AUDIO_ACTION_VOL");
_Static_assert(AUDIO_ACTION_MUTE == 1, "AUDIO_ACTION_MUTE");
_Static_assert(AUDIO_ACTION_PTT == 2, "AUDIO_ACTION_PTT");
_Static_assert(AUDIO_ACTION_PTM == 3, "AUDIO_ACTION_PTM");
_Static_assert(sizeof(enum audio_action_type) == sizeof(int), "enum audio_action_type is passed as int");

void obs_source_audio_volume_apply_lock(obs_source_t *source);
void obs_source_audio_volume_apply_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->audio_actions_mutex);
}

void obs_source_audio_volume_apply_unlock(obs_source_t *source);
void obs_source_audio_volume_apply_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->audio_actions_mutex);
}

size_t obs_source_audio_volume_apply_action_count(const obs_source_t *source);
size_t obs_source_audio_volume_apply_action_count(const obs_source_t *source)
{
	return source->audio_actions.num;
}

uint64_t obs_source_audio_volume_apply_action_timestamp(const obs_source_t *source, size_t index);
uint64_t obs_source_audio_volume_apply_action_timestamp(const obs_source_t *source, size_t index)
{
	return source->audio_actions.array[index].timestamp;
}

int obs_source_audio_volume_apply_action_type(const obs_source_t *source, size_t index);
int obs_source_audio_volume_apply_action_type(const obs_source_t *source, size_t index)
{
	return (int)source->audio_actions.array[index].type;
}

/* The union member AUDIO_ACTION_VOL reads. */
float obs_source_audio_volume_apply_action_vol(const obs_source_t *source, size_t index);
float obs_source_audio_volume_apply_action_vol(const obs_source_t *source, size_t index)
{
	return source->audio_actions.array[index].vol;
}

/* The union member the other three types read. */
bool obs_source_audio_volume_apply_action_set(const obs_source_t *source, size_t index);
bool obs_source_audio_volume_apply_action_set(const obs_source_t *source, size_t index)
{
	return source->audio_actions.array[index].set;
}

void obs_source_audio_volume_apply_erase_action(obs_source_t *source, size_t index);
void obs_source_audio_volume_apply_erase_action(obs_source_t *source, size_t index)
{
	da_erase(source->audio_actions, index);
}

uint64_t obs_source_audio_volume_apply_audio_ts(const obs_source_t *source);
uint64_t obs_source_audio_volume_apply_audio_ts(const obs_source_t *source)
{
	return source->audio_ts;
}

uint32_t obs_source_audio_volume_apply_audio_mixers(const obs_source_t *source);
uint32_t obs_source_audio_volume_apply_audio_mixers(const obs_source_t *source)
{
	return source->audio_mixers;
}

/* Whether custom_audio_render() is the caller whose callback can write every
 * mix and channel (#3194). */
bool obs_source_audio_volume_apply_has_audio_render(const obs_source_t *source);
bool obs_source_audio_volume_apply_has_audio_render(const obs_source_t *source)
{
	return source->info.audio_render != NULL;
}

void obs_source_audio_volume_apply_set_volume(obs_source_t *source, float volume);
void obs_source_audio_volume_apply_set_volume(obs_source_t *source, float volume)
{
	source->volume = volume;
}

void obs_source_audio_volume_apply_set_muted(obs_source_t *source, bool muted);
void obs_source_audio_volume_apply_set_muted(obs_source_t *source, bool muted)
{
	source->muted = muted;
}

void obs_source_audio_volume_apply_set_push_to_talk_pressed(obs_source_t *source, bool pressed);
void obs_source_audio_volume_apply_set_push_to_talk_pressed(obs_source_t *source, bool pressed)
{
	source->push_to_talk_pressed = pressed;
}

void obs_source_audio_volume_apply_set_push_to_mute_pressed(obs_source_t *source, bool pressed);
void obs_source_audio_volume_apply_set_push_to_mute_pressed(obs_source_t *source, bool pressed)
{
	source->push_to_mute_pressed = pressed;
}

/* Every mix and channel: one allocation (allocate_audio_output_buffer()). */
void obs_source_audio_volume_apply_clear(obs_source_t *source);
void obs_source_audio_volume_apply_clear(obs_source_t *source)
{
	memset(source->audio_output_buf[0][0], 0,
	       AUDIO_OUTPUT_FRAMES * sizeof(float) * MAX_AUDIO_CHANNELS * MAX_AUDIO_MIXES);
}

/* One mix's first `samples` floats: the tick path's clear (#3194). A mix's
 * channels follow each other and `samples` is AUDIO_OUTPUT_FRAMES * channels,
 * so it stays inside the mix. */
void obs_source_audio_volume_apply_clear_mix(obs_source_t *source, size_t mix, size_t samples);
void obs_source_audio_volume_apply_clear_mix(obs_source_t *source, size_t mix, size_t samples)
{
	memset(source->audio_output_buf[mix][0], 0, sizeof(float) * samples);
}

/* source->audio_output_buf[mix][channel]: AUDIO_OUTPUT_FRAMES samples, and
 * a mix's channels follow each other. */
float *obs_source_audio_volume_apply_output(obs_source_t *source, size_t mix, size_t channel);
float *obs_source_audio_volume_apply_output(obs_source_t *source, size_t mix, size_t channel)
{
	return source->audio_output_buf[mix][channel];
}
