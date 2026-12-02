#include "libobs/build/libobs-graphics.pch.h"

extern graphics_t *obs_graphics_indexbuffer_context(void);

#define thread_graphics gs_get_context()
#define gs_valid(function) (obs_graphics_indexbuffer_context() != NULL)

gs_indexbuffer_t *gs_indexbuffer_create(enum gs_index_type type, void *indices, size_t num, uint32_t flags)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_indexbuffer_create"))
		return NULL;

	if (indices && num && (flags & GS_DUP_BUFFER) != 0) {
		size_t size = type == GS_UNSIGNED_SHORT ? 2 : 4;
		indices = bmemdup(indices, size * num);
	}

	gs_indexbuffer_t *buffer =
		graphics->exports.device_indexbuffer_create(graphics->device, type, indices, num, flags);
	/* The source profiler's GPU memory table (#6087). */
	gs_memory_created(graphics, buffer, gs_memory_indexbuffer(type, num));
	return buffer;
}

#undef gs_valid
#undef thread_graphics
