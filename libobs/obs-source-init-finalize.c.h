#include "libobs/build/libobs.pch.h"

/* obs_source_init_finalize(), the step obs_source_create_internal() runs on
 * a new source after its initialization and creation: the audio source list,
 * the public name list or the canvas, a private source's weak canvas, and
 * the UUID list. Moved verbatim out of obs-source.c.h (#5990); it is static
 * and reached through the hidden wrapper
 * obs_source_create_internal_finalize() (no EXPORT). is_audio_source() and
 * requires_canvas() are in obs-source-destroy.c.h with obs_source_destroy()
 * (#5998); this file reads the flags through its own copies, mapped onto
 * the original names for the moved code. */

static inline bool source_init_finalize_is_audio_source(const struct obs_source *source)
{
	return source->info.output_flags & OBS_SOURCE_AUDIO;
}

static inline bool source_init_finalize_requires_canvas(const struct obs_source *source)
{
	return source->info.output_flags & OBS_SOURCE_REQUIRES_CANVAS;
}

#define is_audio_source source_init_finalize_is_audio_source
#define requires_canvas source_init_finalize_requires_canvas

static void obs_source_init_finalize(struct obs_source *source, obs_canvas_t *canvas)
{
	if (is_audio_source(source)) {
		pthread_mutex_lock(&obs->data.audio_sources_mutex);

		source->next_audio_source = obs->data.first_audio_source;
		source->prev_next_audio_source = &obs->data.first_audio_source;
		if (obs->data.first_audio_source)
			obs->data.first_audio_source->prev_next_audio_source = &source->next_audio_source;
		obs->data.first_audio_source = source;

		pthread_mutex_unlock(&obs->data.audio_sources_mutex);
	}

	if (!source->context.private) {
		if (requires_canvas(source)) {
			obs_canvas_insert_source(canvas, source);
		} else {
			obs_context_data_insert_name(&source->context, &obs->data.sources_mutex,
						     &obs->data.public_sources);
		}
	} else if (requires_canvas(source)) {
		source->canvas = obs_canvas_get_weak_canvas(canvas);
	}
	obs_context_data_insert_uuid(&source->context, &obs->data.sources_mutex, &obs->data.sources);
}

#undef is_audio_source
#undef requires_canvas

void obs_source_create_internal_finalize(struct obs_source *source, obs_canvas_t *canvas);
void obs_source_create_internal_finalize(struct obs_source *source, obs_canvas_t *canvas)
{
	obs_source_init_finalize(source, canvas);
}
