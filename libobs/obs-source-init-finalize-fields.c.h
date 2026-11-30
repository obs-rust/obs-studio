#include "libobs/build/libobs.pch.h"

/* What obs_source_init_finalize() reads, links and calls (the obs-source shim
 * of obs_source_create_internal_finalize(), #5990): each is one field read,
 * one statement of the audio list link, one mutex call or one libobs call. */

uint32_t obs_source_init_finalize_output_flags(const obs_source_t *source);
uint32_t obs_source_init_finalize_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

void obs_source_init_finalize_lock_audio_sources(void);
void obs_source_init_finalize_lock_audio_sources(void)
{
	pthread_mutex_lock(&obs->data.audio_sources_mutex);
}

void obs_source_init_finalize_set_next_to_first(obs_source_t *source);
void obs_source_init_finalize_set_next_to_first(obs_source_t *source)
{
	source->next_audio_source = obs->data.first_audio_source;
}

void obs_source_init_finalize_set_prev_next_to_head(obs_source_t *source);
void obs_source_init_finalize_set_prev_next_to_head(obs_source_t *source)
{
	source->prev_next_audio_source = &obs->data.first_audio_source;
}

bool obs_source_init_finalize_has_first(void);
bool obs_source_init_finalize_has_first(void)
{
	return obs->data.first_audio_source != NULL;
}

void obs_source_init_finalize_link_first_back(obs_source_t *source);
void obs_source_init_finalize_link_first_back(obs_source_t *source)
{
	obs->data.first_audio_source->prev_next_audio_source = &source->next_audio_source;
}

void obs_source_init_finalize_set_first(obs_source_t *source);
void obs_source_init_finalize_set_first(obs_source_t *source)
{
	obs->data.first_audio_source = source;
}

void obs_source_init_finalize_unlock_audio_sources(void);
void obs_source_init_finalize_unlock_audio_sources(void)
{
	pthread_mutex_unlock(&obs->data.audio_sources_mutex);
}

bool obs_source_init_finalize_is_private(const obs_source_t *source);
bool obs_source_init_finalize_is_private(const obs_source_t *source)
{
	return source->context.private;
}

void obs_source_init_finalize_canvas_insert(obs_source_t *source, obs_canvas_t *canvas);
void obs_source_init_finalize_canvas_insert(obs_source_t *source, obs_canvas_t *canvas)
{
	obs_canvas_insert_source(canvas, source);
}

void obs_source_init_finalize_insert_name(obs_source_t *source);
void obs_source_init_finalize_insert_name(obs_source_t *source)
{
	obs_context_data_insert_name(&source->context, &obs->data.sources_mutex, &obs->data.public_sources);
}

void obs_source_init_finalize_set_weak_canvas(obs_source_t *source, obs_canvas_t *canvas);
void obs_source_init_finalize_set_weak_canvas(obs_source_t *source, obs_canvas_t *canvas)
{
	source->canvas = obs_canvas_get_weak_canvas(canvas);
}

void obs_source_init_finalize_insert_uuid(obs_source_t *source);
void obs_source_init_finalize_insert_uuid(obs_source_t *source)
{
	obs_context_data_insert_uuid(&source->context, &obs->data.sources_mutex, &obs->data.sources);
}

_Static_assert(OBS_SOURCE_AUDIO == (1 << 1), "obs-source::source_init_finalize::OBS_SOURCE_AUDIO");
_Static_assert(OBS_SOURCE_REQUIRES_CANVAS == (1 << 17), "obs-source::source_init_finalize::OBS_SOURCE_REQUIRES_CANVAS");
