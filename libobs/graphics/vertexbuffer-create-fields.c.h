#include "libobs/build/libobs-graphics.pch.h"

/* Keep private context/device layout and variadic logging at the C boundary. */
graphics_t *obs_graphics_vertexbuffer_create_context(void);
graphics_t *obs_graphics_vertexbuffer_create_context(void)
{
	graphics_t *graphics = gs_get_context();
	if (!graphics)
		blog(LOG_DEBUG, "%s: called while not in a graphics context", "gs_vertexbuffer_create");
	return graphics;
}

gs_vertbuffer_t *obs_graphics_vertexbuffer_create_dispatch(graphics_t *graphics, struct gs_vb_data *data,
							   uint32_t flags);
gs_vertbuffer_t *obs_graphics_vertexbuffer_create_dispatch(graphics_t *graphics, struct gs_vb_data *data,
							   uint32_t flags)
{
	/* The size first: the device owns `data` from here on (#6087). */
	const uint64_t bytes = gs_memory_vertexbuffer(data);
	gs_vertbuffer_t *buffer = graphics->exports.device_vertexbuffer_create(graphics->device, data, flags);
	gs_memory_created(graphics, buffer, bytes);
	return buffer;
}
