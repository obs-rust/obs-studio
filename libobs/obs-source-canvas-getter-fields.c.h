#include "libobs/build/libobs.pch.h"

/* A weak reference of the caller's own on the source's canvas (NULL without
 * one). obs_canvas_remove_source() may drop the source's reference at any time,
 * so nobody reads source->canvas and then uses it without this (#7743). */
obs_weak_canvas_t *obs_source_canvas_getter_weak(const obs_source_t *source)
{
	pthread_mutex_t *link = obs_source_canvas_link_mutex(source);

	pthread_mutex_lock(link);
	obs_weak_canvas_t *weak = source->canvas;
	obs_weak_canvas_addref(weak);
	pthread_mutex_unlock(link);
	return weak;
}
