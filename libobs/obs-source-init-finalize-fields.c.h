#include "libobs/build/libobs.pch.h"

/* What obs_source_init_finalize() reads and calls (the obs-source shim of
 * obs_source_create_internal_finalize(), #5990): each is one field read or one
 * libobs call. The audio source list is obs-source-audio-list-fields.c.h's. */

uint32_t obs_source_init_finalize_output_flags(const obs_source_t *source);
uint32_t obs_source_init_finalize_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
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
