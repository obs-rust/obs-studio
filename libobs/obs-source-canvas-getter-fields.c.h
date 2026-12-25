#include "libobs/build/libobs.pch.h"

/* A weak reference of the caller's own on the source's canvas (NULL without
 * one). obs_canvas_remove_source() may drop the source's reference at any time,
 * so nobody reads source->canvas and then uses it without this (#7743). */
obs_weak_canvas_t *obs_source_canvas_getter_weak(const obs_source_t *source)
{
	pthread_mutex_t *link = obs_source_canvas_link_mutex(source);

	/* A source whose mutex was never initialized is not shared with another
	 * thread. w32-pthreads refuses to lock it and crashes on the unlock. */
	bool locked = pthread_mutex_lock(link) == 0;
	obs_weak_canvas_t *weak = source->canvas;
	obs_weak_canvas_addref(weak);
	if (locked)
		pthread_mutex_unlock(link);
	return weak;
}
