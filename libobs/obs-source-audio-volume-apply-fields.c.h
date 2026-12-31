#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust obs_source_apply_audio_volume()
 * (obs-internal.h, no EXPORT; obs-source::ffi::source_audio_volume_apply,
 * #5915), each one access of obs-source-audio-volume-apply.c.h:
 * audio_mixers, the four fields an action sets, the clear of every mix and a
 * channel's output buffer. The callers pass a live source. The queue is
 * obs-source-audio-actions-fields.c.h's. */

/* The only definition: this file is in libobs.core-source, which the hybrid
 * library and the C reference both link. See obs-source-audio-known-zero.h. */
volatile bool obs_source_audio_shared[1 << OBS_SOURCE_AUDIO_SHARED_BITS];

uint32_t obs_source_audio_volume_apply_audio_mixers(const obs_source_t *source);
uint32_t obs_source_audio_volume_apply_audio_mixers(const obs_source_t *source)
{
	return source->audio_mixers;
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

/* Every mix and channel that is not known to be zero. */
void obs_source_audio_volume_apply_clear(obs_source_t *source);
void obs_source_audio_volume_apply_clear(obs_source_t *source)
{
	obs_source_audio_zero_clear_all(source);
}

/* source->audio_output_buf[mix][channel]: AUDIO_OUTPUT_FRAMES samples, and
 * a mix's channels follow each other. For the multiplies. */
float *obs_source_audio_volume_apply_output(obs_source_t *source, size_t mix, size_t channel);
float *obs_source_audio_volume_apply_output(obs_source_t *source, size_t mix, size_t channel)
{
	obs_source_audio_zero_multiplied(source, mix);
	return source->audio_output_buf[mix][channel];
}
