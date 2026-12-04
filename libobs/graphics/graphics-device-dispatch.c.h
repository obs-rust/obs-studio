#include "libobs/build/libobs-graphics.pch.h"

/* C reference for the free graphics device-dispatch exports. This unit sorts
 * before graphics.c.h, so it carries its own copy of the context validator
 * and pointer check (BUILD.md). The context is read through the existing
 * accessor. */
#define thread_graphics gs_get_context()

static inline bool device_dispatch_ref_obj_valid(const void *obj, const char *f, const char *name)
{
	if (!obj) {
		blog(LOG_DEBUG, "%s: Null '%s' parameter", f, name);
		return false;
	}

	return true;
}

static inline bool device_dispatch_ref_valid(const char *f)
{
	if (!thread_graphics) {
		blog(LOG_DEBUG, "%s: called while not in a graphics context", f);
		return false;
	}

	return true;
}

#define gs_obj_valid device_dispatch_ref_obj_valid
#define gs_valid device_dispatch_ref_valid
#define ptr_valid(ptr, func) gs_obj_valid(ptr, func, #ptr)
#define gs_valid_p(func, param1) (gs_valid(func) && ptr_valid(param1, func))

void gs_enum_adapters(bool (*callback)(void *param, const char *name, uint32_t id), void *param)
{
	/* ISO C forbids passing a function pointer where gs_valid_p() takes an
	 * object pointer, and -Wpedantic rejects the cast (#2623); pass the value
	 * through a union instead. */
	union {
		void *obj;
		__typeof__(callback) fn;
	} callback_obj = {.fn = callback};
	graphics_t *graphics = thread_graphics;

	if (!gs_valid_p("gs_enum_adapters", callback_obj.obj))
		return;

	if (graphics->exports.device_enum_adapters) {
		if (graphics->exports.device_enum_adapters(graphics->device, callback, param)) {
			return;
		}
	}

	/* If the subsystem does not currently support device enumeration of
	 * adapters or fails to enumerate adapters, just set it to one adapter
	 * named "Default" */
	callback(param, "Default", 0);
}

gs_effect_t *gs_get_effect(void)
{
	if (!gs_valid("gs_get_effect"))
		return NULL;

	return thread_graphics ? thread_graphics->cur_effect : NULL;
}

enum gs_color_space gs_get_color_space(void)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_get_color_space"))
		return GS_CS_SRGB;

	return graphics->exports.device_get_color_space(graphics->device);
}

gs_texture_t *gs_get_render_target(void)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_get_render_target"))
		return NULL;

	return graphics->exports.device_get_render_target(graphics->device);
}

gs_zstencil_t *gs_get_zstencil_target(void)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_get_zstencil_target"))
		return NULL;

	return graphics->exports.device_get_zstencil_target(graphics->device);
}

void gs_set_render_target_with_color_space(gs_texture_t *tex, gs_zstencil_t *zstencil, enum gs_color_space space)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_set_render_target_with_color_space"))
		return;

	graphics->exports.device_set_render_target_with_color_space(graphics->device, tex, zstencil, space);
}

void gs_enable_framebuffer_srgb(bool enable)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_enable_framebuffer_srgb"))
		return;

	graphics->exports.device_enable_framebuffer_srgb(graphics->device, enable);
}

bool gs_framebuffer_srgb_enabled(void)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_framebuffer_srgb_enabled"))
		return false;

	return graphics->exports.device_framebuffer_srgb_enabled(graphics->device);
}

void gs_stage_texture(gs_stagesurf_t *dst, gs_texture_t *src)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_stage_texture"))
		return;

	graphics->exports.device_stage_texture(graphics->device, dst, src);
}

bool gs_is_monitor_hdr(void *monitor)
{
	if (!gs_valid("gs_is_monitor_hdr"))
		return false;

	return thread_graphics->exports.device_is_monitor_hdr(thread_graphics->device, monitor);
}

void gs_debug_marker_begin(const float color[4], const char *markername)
{
	if (!gs_valid("gs_debug_marker_begin"))
		return;

	if (!markername)
		markername = "(null)";

	thread_graphics->exports.device_debug_marker_begin(thread_graphics->device, markername, color);
}

void gs_debug_marker_end(void)
{
	if (!gs_valid("gs_debug_marker_end"))
		return;

	thread_graphics->exports.device_debug_marker_end(thread_graphics->device);
}

#undef gs_valid_p
#undef ptr_valid
#undef gs_valid
#undef gs_obj_valid
#undef thread_graphics
