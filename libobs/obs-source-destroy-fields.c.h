#include "libobs/build/libobs.pch.h"

/* What obs_source_destroy() reads, stores, locks, frees, logs and calls (the
 * hidden obs-source export of obs_source_destroy(), #5998): each is one field
 * read or store, one mutex call, one list free, one log line or one call.
 * obs_source_destroy_defer() is the hidden obs-source export of the same
 * name (#6001; no EXPORT). */

void obs_source_destroy_defer(struct obs_source *source);

bool obs_source_destroy_valid(obs_source_t *source);
bool obs_source_destroy_valid(obs_source_t *source)
{
	return obs_source_valid(source, "obs_source_destroy");
}

bool obs_source_destroy_set_destroying(obs_source_t *source);
bool obs_source_destroy_set_destroying(obs_source_t *source)
{
	return os_atomic_set_long(&source->destroying, true) == true;
}

void obs_source_destroy_log_double_destroy(void);
void obs_source_destroy_log_double_destroy(void)
{
	blog(LOG_ERROR, "Double destroy just occurred. "
			"Something called addref on a source "
			"after it was already fully released, "
			"I guess.");
}

uint32_t obs_source_destroy_output_flags(const obs_source_t *source);
uint32_t obs_source_destroy_output_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

void obs_source_destroy_lock_audio_cb(obs_source_t *source);
void obs_source_destroy_lock_audio_cb(obs_source_t *source)
{
	pthread_mutex_lock(&source->audio_cb_mutex);
}

void obs_source_destroy_free_audio_cb_list(obs_source_t *source);
void obs_source_destroy_free_audio_cb_list(obs_source_t *source)
{
	da_free(source->audio_cb_list);
}

void obs_source_destroy_unlock_audio_cb(obs_source_t *source);
void obs_source_destroy_unlock_audio_cb(obs_source_t *source)
{
	pthread_mutex_unlock(&source->audio_cb_mutex);
}

void obs_source_destroy_lock_caption_cb(obs_source_t *source);
void obs_source_destroy_lock_caption_cb(obs_source_t *source)
{
	pthread_mutex_lock(&source->caption_cb_mutex);
}

void obs_source_destroy_free_caption_cb_list(obs_source_t *source);
void obs_source_destroy_free_caption_cb_list(obs_source_t *source)
{
	da_free(source->caption_cb_list);
}

void obs_source_destroy_unlock_caption_cb(obs_source_t *source);
void obs_source_destroy_unlock_caption_cb(obs_source_t *source)
{
	pthread_mutex_unlock(&source->caption_cb_mutex);
}

uint32_t obs_source_destroy_info_type(const obs_source_t *source);
uint32_t obs_source_destroy_info_type(const obs_source_t *source)
{
	return (uint32_t)source->info.type;
}

void obs_source_destroy_transition_clear(obs_source_t *source);
void obs_source_destroy_transition_clear(obs_source_t *source)
{
	obs_transition_clear(source);
}

void obs_source_destroy_lock_audio_sources(void);
void obs_source_destroy_lock_audio_sources(void)
{
	pthread_mutex_lock(&obs->data.audio_sources_mutex);
}

bool obs_source_destroy_has_prev_next(const obs_source_t *source);
bool obs_source_destroy_has_prev_next(const obs_source_t *source)
{
	return source->prev_next_audio_source != NULL;
}

void obs_source_destroy_unlink(obs_source_t *source);
void obs_source_destroy_unlink(obs_source_t *source)
{
	*source->prev_next_audio_source = source->next_audio_source;
}

bool obs_source_destroy_has_next(const obs_source_t *source);
bool obs_source_destroy_has_next(const obs_source_t *source)
{
	return source->next_audio_source != NULL;
}

void obs_source_destroy_link_next_back(obs_source_t *source);
void obs_source_destroy_link_next_back(obs_source_t *source)
{
	source->next_audio_source->prev_next_audio_source = source->prev_next_audio_source;
}

void obs_source_destroy_unlock_audio_sources(void);
void obs_source_destroy_unlock_audio_sources(void)
{
	pthread_mutex_unlock(&obs->data.audio_sources_mutex);
}

bool obs_source_destroy_has_filter_parent(const obs_source_t *source);
bool obs_source_destroy_has_filter_parent(const obs_source_t *source)
{
	return obs_filter_link_load(&source->filter_parent) != NULL;
}

void obs_source_destroy_remove_from_parent(obs_source_t *source);
void obs_source_destroy_remove_from_parent(obs_source_t *source)
{
	obs_source_filter_remove_refless(obs_filter_link_load(&source->filter_parent), source);
}

bool obs_source_destroy_has_filters(const obs_source_t *source);
bool obs_source_destroy_has_filters(const obs_source_t *source)
{
	return source->filters.num != 0;
}

void obs_source_destroy_remove_first_filter(obs_source_t *source);
void obs_source_destroy_remove_first_filter(obs_source_t *source)
{
	obs_source_filter_remove(source, source->filters.array[0]);
}

void obs_source_destroy_remove_uuid(obs_source_t *source);
void obs_source_destroy_remove_uuid(obs_source_t *source)
{
	obs_context_data_remove_uuid(&source->context, &obs->data.sources_mutex, &obs->data.sources);
}

bool obs_source_destroy_is_private(const obs_source_t *source);
bool obs_source_destroy_is_private(const obs_source_t *source)
{
	return source->context.private;
}

void obs_source_destroy_canvas_remove(obs_source_t *source);
void obs_source_destroy_canvas_remove(obs_source_t *source)
{
	obs_canvas_remove_source(source);
}

void obs_source_destroy_remove_name(obs_source_t *source);
void obs_source_destroy_remove_name(obs_source_t *source)
{
	obs_context_data_remove_name(&source->context, &obs->data.sources_mutex, &obs->data.public_sources);
}

bool obs_source_destroy_has_canvas(const obs_source_t *source);
bool obs_source_destroy_has_canvas(const obs_source_t *source)
{
	return source->canvas != NULL;
}

void obs_source_destroy_release_weak_canvas(obs_source_t *source);
void obs_source_destroy_release_weak_canvas(obs_source_t *source)
{
	obs_weak_canvas_release(source->canvas);
}

void obs_source_destroy_clear_canvas(obs_source_t *source);
void obs_source_destroy_clear_canvas(obs_source_t *source)
{
	source->canvas = NULL;
}

void obs_source_destroy_profiler_remove(obs_source_t *source);
void obs_source_destroy_profiler_remove(obs_source_t *source)
{
	source_profiler_remove_source(source);
}

void obs_source_destroy_queue_defer(obs_source_t *source);
void obs_source_destroy_queue_defer(obs_source_t *source)
{
	os_task_queue_queue_task(obs->destruction_task_thread, (os_task_t)obs_source_destroy_defer, source);
}

_Static_assert(OBS_SOURCE_AUDIO == (1 << 1), "obs-source::source_destroy::OBS_SOURCE_AUDIO");
_Static_assert(OBS_SOURCE_REQUIRES_CANVAS == (1 << 17), "obs-source::source_destroy::OBS_SOURCE_REQUIRES_CANVAS");
_Static_assert(OBS_SOURCE_TYPE_TRANSITION == 2, "obs-source::source_destroy::OBS_SOURCE_TYPE_TRANSITION");
