#include "libobs/build/libobs.pch.h"

/* What the walks over a source's filters reach in libobs (the obs-source
 * shim): the slot of their state, and the queue that releases a filter
 * without the caller's locks. */
void **obs_source_filter_walk_state(obs_source_t *source)
{
	return &source->filter_walk_state;
}

void obs_source_filter_walk_release_later(obs_source_t *filter)
{
	os_task_queue_queue_task(obs->destruction_task_thread, (os_task_t)obs_source_release, filter);
}
