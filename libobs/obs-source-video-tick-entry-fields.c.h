#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust obs_source_video_tick() (declared in
 * obs-internal.h, no EXPORT; obs-source::ffi::source_video_tick_entry,
 * #5964), each one access of obs-source-video-tick-entry.c.h: the validity
 * check, info.type, obs_transition_tick(), info.output_flags, async_tick(),
 * process_media_actions(), defer_update_count, obs_source_deferred_update(),
 * filter_texrender and its reset, show_refs, showing, activate_refs,
 * active, the show, hide, activate and deactivate steps, filters.num and
 * its entries, context.data, info.video_tick and its call, async_rendered
 * and deinterlace_rendered. Rust decides what runs, and in what order. The
 * caller passes a live source (the validity check takes NULL) and an index
 * below the count read before. async_tick() and process_media_actions() are
 * declared in obs-source-video-tick-entry.c.h, which is not in this group
 * once ported; they are declared here too. */

void process_media_actions(obs_source_t *source);
void async_tick(obs_source_t *source);

/* obs-source::video_tick mirrors the type and the two flags. */
_Static_assert(OBS_SOURCE_VIDEO_TICK_TYPE_TRANSITION == OBS_SOURCE_TYPE_TRANSITION, "OBS_SOURCE_TYPE_TRANSITION");
_Static_assert(OBS_SOURCE_VIDEO_TICK_ASYNC == OBS_SOURCE_ASYNC, "OBS_SOURCE_ASYNC");
_Static_assert(OBS_SOURCE_VIDEO_TICK_CONTROLLABLE_MEDIA == OBS_SOURCE_CONTROLLABLE_MEDIA,
	       "OBS_SOURCE_CONTROLLABLE_MEDIA");
_Static_assert(sizeof(enum obs_source_type) == sizeof(int), "enum obs_source_type is passed as int");

bool obs_source_video_tick_entry_valid(const obs_source_t *source);
bool obs_source_video_tick_entry_valid(const obs_source_t *source)
{
	return obs_source_valid(source, "obs_source_video_tick");
}

int obs_source_video_tick_entry_type(const obs_source_t *source);
int obs_source_video_tick_entry_type(const obs_source_t *source)
{
	return (int)source->info.type;
}

void obs_source_video_tick_entry_transition_tick(obs_source_t *source, float seconds);
void obs_source_video_tick_entry_transition_tick(obs_source_t *source, float seconds)
{
	obs_transition_tick(source, seconds);
}

uint32_t obs_source_video_tick_entry_flags(const obs_source_t *source);
uint32_t obs_source_video_tick_entry_flags(const obs_source_t *source)
{
	return source->info.output_flags;
}

void obs_source_video_tick_entry_async_tick(obs_source_t *source);
void obs_source_video_tick_entry_async_tick(obs_source_t *source)
{
	async_tick(source);
}

void obs_source_video_tick_entry_media_actions(obs_source_t *source);
void obs_source_video_tick_entry_media_actions(obs_source_t *source)
{
	process_media_actions(source);
}

long obs_source_video_tick_entry_defer_update_count(obs_source_t *source);
long obs_source_video_tick_entry_defer_update_count(obs_source_t *source)
{
	return os_atomic_load_long(&source->defer_update_count);
}

void obs_source_video_tick_entry_deferred_update(obs_source_t *source);
void obs_source_video_tick_entry_deferred_update(obs_source_t *source)
{
	obs_source_deferred_update(source);
}

bool obs_source_video_tick_entry_has_filter_texrender(const obs_source_t *source);
bool obs_source_video_tick_entry_has_filter_texrender(const obs_source_t *source)
{
	return source->filter_texrender != NULL;
}

void obs_source_video_tick_entry_reset_filter_texrender(obs_source_t *source);
void obs_source_video_tick_entry_reset_filter_texrender(obs_source_t *source)
{
	gs_texrender_reset(source->filter_texrender);
}

long obs_source_video_tick_entry_show_refs(obs_source_t *source);
long obs_source_video_tick_entry_show_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->show_refs);
}

bool obs_source_video_tick_entry_showing(const obs_source_t *source);
bool obs_source_video_tick_entry_showing(const obs_source_t *source)
{
	return source->showing;
}

void obs_source_video_tick_entry_show(obs_source_t *source);
void obs_source_video_tick_entry_show(obs_source_t *source)
{
	show_source(source);
}

void obs_source_video_tick_entry_hide(obs_source_t *source);
void obs_source_video_tick_entry_hide(obs_source_t *source)
{
	hide_source(source);
}

void obs_source_video_tick_entry_set_showing(obs_source_t *source, bool showing);
void obs_source_video_tick_entry_set_showing(obs_source_t *source, bool showing)
{
	source->showing = showing;
}

long obs_source_video_tick_entry_activate_refs(obs_source_t *source);
long obs_source_video_tick_entry_activate_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->activate_refs);
}

bool obs_source_video_tick_entry_active(const obs_source_t *source);
bool obs_source_video_tick_entry_active(const obs_source_t *source)
{
	return source->active;
}

void obs_source_video_tick_entry_activate(obs_source_t *source);
void obs_source_video_tick_entry_activate(obs_source_t *source)
{
	activate_source(source);
}

void obs_source_video_tick_entry_deactivate(obs_source_t *source);
void obs_source_video_tick_entry_deactivate(obs_source_t *source)
{
	deactivate_source(source);
}

void obs_source_video_tick_entry_set_active(obs_source_t *source, bool active);
void obs_source_video_tick_entry_set_active(obs_source_t *source, bool active)
{
	source->active = active;
}

size_t obs_source_video_tick_entry_filter_count(const obs_source_t *source);
size_t obs_source_video_tick_entry_filter_count(const obs_source_t *source)
{
	return source->filters.num;
}

/* The filter walk's copy of the list (#6497): filters.num and its entries
 * are read only between these two. */
void obs_source_video_tick_entry_lock_filters(obs_source_t *source);
void obs_source_video_tick_entry_lock_filters(obs_source_t *source)
{
	pthread_mutex_lock(&source->filter_mutex);
}

void obs_source_video_tick_entry_unlock_filters(obs_source_t *source);
void obs_source_video_tick_entry_unlock_filters(obs_source_t *source)
{
	pthread_mutex_unlock(&source->filter_mutex);
}

/* A new reference on filters.array[index], NULL for a filter whose last
 * reference is gone. */
obs_source_t *obs_source_video_tick_entry_filter_get_ref(const obs_source_t *source, size_t index);
obs_source_t *obs_source_video_tick_entry_filter_get_ref(const obs_source_t *source, size_t index)
{
	return obs_source_get_ref(source->filters.array[index]);
}

void obs_source_video_tick_entry_release_filter(obs_source_t *filter);
void obs_source_video_tick_entry_release_filter(obs_source_t *filter)
{
	obs_source_release(filter);
}

bool obs_source_video_tick_entry_has_data(const obs_source_t *source);
bool obs_source_video_tick_entry_has_data(const obs_source_t *source)
{
	return source->context.data != NULL;
}

bool obs_source_video_tick_entry_has_video_tick(const obs_source_t *source);
bool obs_source_video_tick_entry_has_video_tick(const obs_source_t *source)
{
	return source->info.video_tick != NULL;
}

void obs_source_video_tick_entry_call_video_tick(obs_source_t *source, float seconds);
void obs_source_video_tick_entry_call_video_tick(obs_source_t *source, float seconds)
{
	obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
	source->info.video_tick(source->context.data, seconds);
	obs_gpu_owner_pop(gpu_previous);
}

void obs_source_video_tick_entry_clear_async_rendered(obs_source_t *source);
void obs_source_video_tick_entry_clear_async_rendered(obs_source_t *source)
{
	source->async_rendered = false;
}

void obs_source_video_tick_entry_clear_deinterlace_rendered(obs_source_t *source);
void obs_source_video_tick_entry_clear_deinterlace_rendered(obs_source_t *source)
{
	source->deinterlace_rendered = false;
}
