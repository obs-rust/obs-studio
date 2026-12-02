#include "libobs/build/libobs-graphics.pch.h"

/* Private graphics layout, the debug lines and the device ABI for the Rust
 * viewport, scissor and projection calls
 * (obs-graphics::viewport_entrypoints): the context read, gs_valid's and
 * ptr_valid's debug lines, and one device dispatch per call. */
graphics_t *obs_graphics_viewport_entry_context(void);
graphics_t *obs_graphics_viewport_entry_context(void)
{
	return gs_get_context();
}

void obs_graphics_viewport_entry_debug(const char *function, bool null_rect);
void obs_graphics_viewport_entry_debug(const char *function, bool null_rect)
{
	if (null_rect)
		blog(LOG_DEBUG, "%s: Null 'rect' parameter", function);
	else
		blog(LOG_DEBUG, "%s: called while not in a graphics context", function);
}

void obs_graphics_viewport_entry_set(graphics_t *graphics, int x, int y, int width, int height);
void obs_graphics_viewport_entry_set(graphics_t *graphics, int x, int y, int width, int height)
{
	graphics->exports.device_set_viewport(graphics->device, x, y, width, height);
}

void obs_graphics_viewport_entry_get(graphics_t *graphics, struct gs_rect *rect);
void obs_graphics_viewport_entry_get(graphics_t *graphics, struct gs_rect *rect)
{
	graphics->exports.device_get_viewport(graphics->device, rect);
}

void obs_graphics_viewport_entry_scissor(graphics_t *graphics, const struct gs_rect *rect);
void obs_graphics_viewport_entry_scissor(graphics_t *graphics, const struct gs_rect *rect)
{
	graphics->exports.device_set_scissor_rect(graphics->device, rect);
}

void obs_graphics_viewport_entry_ortho(graphics_t *graphics, float left, float right, float top,
				       float bottom, float znear, float zfar);
void obs_graphics_viewport_entry_ortho(graphics_t *graphics, float left, float right, float top,
				       float bottom, float znear, float zfar)
{
	graphics->exports.device_ortho(graphics->device, left, right, top, bottom, znear, zfar);
}

void obs_graphics_viewport_entry_frustum(graphics_t *graphics, float left, float right, float top,
					 float bottom, float znear, float zfar);
void obs_graphics_viewport_entry_frustum(graphics_t *graphics, float left, float right, float top,
					 float bottom, float znear, float zfar)
{
	graphics->exports.device_frustum(graphics->device, left, right, top, bottom, znear, zfar);
}

void obs_graphics_viewport_entry_projection_push(graphics_t *graphics);
void obs_graphics_viewport_entry_projection_push(graphics_t *graphics)
{
	graphics->exports.device_projection_push(graphics->device);
}

void obs_graphics_viewport_entry_projection_pop(graphics_t *graphics);
void obs_graphics_viewport_entry_projection_pop(graphics_t *graphics)
{
	graphics->exports.device_projection_pop(graphics->device);
}
