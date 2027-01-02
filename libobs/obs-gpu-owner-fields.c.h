#include "libobs/build/libobs.pch.h"

/* Private field adapter for the Rust gpu_memory_hook (#6470): the owning
 * source's name stays in C while Rust files the GPU resource under it. */

const char *obs_gpu_owner_name(const obs_source_t *source);
const char *obs_gpu_owner_name(const obs_source_t *source)
{
	return obs_context_name_load(&source->context);
}
