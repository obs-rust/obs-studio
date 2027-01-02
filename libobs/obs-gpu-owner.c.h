#include "libobs/build/libobs.pch.h"

/* The source profiler's GPU memory table (#6087): the source whose callback
 * runs on this thread owns what the callback makes. None is libobs itself
 * (core): canvases, mixes, outputs, encoders, the frontend. */
static THREAD_LOCAL obs_source_t *gpu_owner = NULL;

obs_source_t *obs_gpu_owner_push(obs_source_t *source)
{
	obs_source_t *previous = gpu_owner;
	gpu_owner = source;
	return previous;
}

void obs_gpu_owner_pop(obs_source_t *previous)
{
	gpu_owner = previous;
}

static void gpu_memory_created(const void *resource, uint64_t bytes)
{
	const obs_source_t *owner = gpu_owner;

	if (owner)
		source_profiler_gpu_create(resource, owner, obs_context_name_load(&owner->context),
					   obs_source_get_owner_mod_name(owner), bytes);
	else
		source_profiler_gpu_create(resource, NULL, NULL, NULL, bytes);
}

const struct gs_memory_hook gpu_memory_hook = {
	.created = gpu_memory_created,
	.destroyed = source_profiler_gpu_destroy,
};
