#include "libobs/build/libobs.pch.h"

/* The C reference has no registry of a canvas's sources (#7702): its originals
 * use the table canvas->sources. The adapters of the Rust ports are linked in
 * all the same and name these four, but only the Rust calls the adapters. */

void obs_canvas_registry_insert(void **registry, pthread_mutex_t *mutex, struct obs_context_data *context)
{
	UNUSED_PARAMETER(registry);
	UNUSED_PARAMETER(mutex);
	UNUSED_PARAMETER(context);
	assert(false);
}

void obs_canvas_registry_remove(void **registry, struct obs_context_data *context)
{
	UNUSED_PARAMETER(registry);
	UNUSED_PARAMETER(context);
	assert(false);
}

bool obs_canvas_registry_contains(void **registry, struct obs_context_data *context)
{
	UNUSED_PARAMETER(registry);
	UNUSED_PARAMETER(context);
	assert(false);
	return false;
}

struct obs_context_data *obs_canvas_registry_take(void **registry)
{
	UNUSED_PARAMETER(registry);
	assert(false);
	return NULL;
}
