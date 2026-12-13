#include "libobs/build/libobs.pch.h"

/* obs_source_video_tick() (declared in obs-internal.h, no EXPORT; the video
 * thread runs it once a frame for every source, from tick_sources() in
 * obs-video.c.h), moved verbatim out of obs-source.c.h (#5964). Every
 * decision is in obs-source-video-tick.c.h and every step it dispatches to
 * is split out (async_tick(), process_media_actions(),
 * obs_source_deferred_update(), the show, hide, activate and deactivate
 * steps, obs_transition_tick()); this keeps the field reads in their order
 * and the dispatch. The two steps declared in obs-source.c.h came with it. */

/* process_media_actions(), run by obs_source_video_tick() below, is in
 * obs-source-media-actions.c.h (#5902); no EXPORT. */
void process_media_actions(obs_source_t *source);

/* async_tick(), run by obs_source_video_tick() below, and its
 * filter_frame() and get_closest_frame() steps are in
 * obs-source-async-tick.c.h (#5929); no EXPORT. */
void async_tick(obs_source_t *source);

_Static_assert(OBS_SOURCE_VIDEO_TICK_TYPE_TRANSITION == OBS_SOURCE_TYPE_TRANSITION, "OBS_SOURCE_TYPE_TRANSITION");
_Static_assert(OBS_SOURCE_VIDEO_TICK_ASYNC == OBS_SOURCE_ASYNC, "OBS_SOURCE_ASYNC");
_Static_assert(OBS_SOURCE_VIDEO_TICK_CONTROLLABLE_MEDIA == OBS_SOURCE_CONTROLLABLE_MEDIA,
	       "OBS_SOURCE_CONTROLLABLE_MEDIA");

/* The filters' part of a show, hide, activate or deactivate edge, after the
 * source's own step (#6497): the list is copied under filter_mutex with a
 * reference on each filter, from the last to the first, then the copy is
 * walked with the lock released (a step calls the filter's callback, which
 * can reach back into the source), each filter released after its step. A
 * filter removed or added on another thread meanwhile neither moves the
 * array under the walk nor loses its last reference in it; one already on
 * its way out (no reference left to take) is skipped. */
static void video_tick_filters(obs_source_t *source, void (*step)(obs_source_t *source))
{
	DARRAY(obs_source_t *) filters;
	da_init(filters);

	pthread_mutex_lock(&source->filter_mutex);
	for (size_t i = source->filters.num; i > 0; i--) {
		obs_source_t *filter = obs_source_get_ref(source->filters.array[i - 1]);
		if (filter)
			da_push_back(filters, &filter);
	}
	pthread_mutex_unlock(&source->filter_mutex);

	for (size_t i = 0; i < filters.num; i++) {
		step(filters.array[i]);
		obs_source_release(filters.array[i]);
	}
	da_free(filters);
}

/* The decisions are in obs-source-video-tick.c. Each step asks at its own
 * point, so every field is read and every call made where it was: the
 * output flags are read again for the media step, after async_tick(), and
 * the activate refs are loaded only after the show edge has run. */
void obs_source_video_tick(obs_source_t *source, float seconds)
{
	bool now_showing, now_active, has_data, has_callback;
	enum obs_source_video_tick_edge edge;
	long refs;

	if (!obs_source_valid(source, "obs_source_video_tick"))
		return;

	if (obs_source_video_tick_transition((int)source->info.type))
		obs_transition_tick(source, seconds);

	if (obs_source_video_tick_async(source->info.output_flags))
		async_tick(source);

	if (obs_source_video_tick_media(source->info.output_flags))
		process_media_actions(source);

	if (obs_source_video_tick_deferred_update(os_atomic_load_long(&source->defer_update_count)))
		obs_source_deferred_update(source);

	/* reset the filter render texture information once every frame */
	if (source->filter_texrender)
		gs_texrender_reset(source->filter_texrender);

	/* call show/hide if the reference changed */
	refs = os_atomic_load_long(&source->show_refs);
	edge = obs_source_video_tick_edge(refs, source->showing);
	if (edge != OBS_SOURCE_VIDEO_TICK_EDGE_NONE) {
		now_showing = edge == OBS_SOURCE_VIDEO_TICK_EDGE_ON;
		if (now_showing) {
			show_source(source);
		} else {
			hide_source(source);
		}

		video_tick_filters(source, now_showing ? show_source : hide_source);

		source->showing = now_showing;
	}

	/* call activate/deactivate if the reference changed */
	refs = os_atomic_load_long(&source->activate_refs);
	edge = obs_source_video_tick_edge(refs, source->active);
	if (edge != OBS_SOURCE_VIDEO_TICK_EDGE_NONE) {
		now_active = edge == OBS_SOURCE_VIDEO_TICK_EDGE_ON;
		if (now_active) {
			activate_source(source);
		} else {
			deactivate_source(source);
		}

		video_tick_filters(source, now_active ? activate_source : deactivate_source);

		source->active = now_active;
	}

	/* info.video_tick is set when the source is created, so reading it
	 * without data reads the same value it always has */
	has_data = source->context.data != NULL;
	has_callback = source->info.video_tick != NULL;
	if (obs_source_video_tick_calls_tick(has_data, has_callback)) {
		obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
		source->info.video_tick(source->context.data, seconds);
		obs_gpu_owner_pop(gpu_previous);
	}

	source->async_rendered = false;
	source->deinterlace_rendered = false;
}
