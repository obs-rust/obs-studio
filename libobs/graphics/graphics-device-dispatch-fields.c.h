#include "libobs/build/libobs-graphics.pch.h"

/* Private layout and exact diagnostics only. Rust owns the context guard and
 * every wrapper-side decision; each call below makes exactly one dispatch. */
graphics_t *obs_graphics_device_dispatch_context(void);
graphics_t *obs_graphics_device_dispatch_context(void)
{
	return gs_get_context();
}

void obs_graphics_device_dispatch_debug_context(const char *function);
void obs_graphics_device_dispatch_debug_context(const char *function)
{
	blog(LOG_DEBUG, "%s: called while not in a graphics context", function);
}

void obs_graphics_device_dispatch_debug_callback(const char *function);
void obs_graphics_device_dispatch_debug_callback(const char *function)
{
	blog(LOG_DEBUG, "%s: Null '%s' parameter", function, "callback_obj.obj");
}

bool obs_graphics_device_dispatch_has_enum_adapters(graphics_t *graphics);
bool obs_graphics_device_dispatch_has_enum_adapters(graphics_t *graphics)
{
	return graphics->exports.device_enum_adapters != NULL;
}

bool obs_graphics_device_dispatch_enum_adapters(graphics_t *graphics,
						bool (*callback)(void *param, const char *name, uint32_t id),
						void *param);
bool obs_graphics_device_dispatch_enum_adapters(graphics_t *graphics,
						bool (*callback)(void *param, const char *name, uint32_t id),
						void *param)
{
	return graphics->exports.device_enum_adapters(graphics->device, callback, param);
}

void obs_graphics_device_dispatch_default_adapter(bool (*callback)(void *param, const char *name, uint32_t id),
						  void *param);
void obs_graphics_device_dispatch_default_adapter(bool (*callback)(void *param, const char *name, uint32_t id),
						  void *param)
{
	callback(param, "Default", 0);
}

bool obs_graphics_device_dispatch_framebuffer_srgb_enabled(graphics_t *graphics);
bool obs_graphics_device_dispatch_framebuffer_srgb_enabled(graphics_t *graphics)
{
	return graphics->exports.device_framebuffer_srgb_enabled(graphics->device);
}

bool obs_graphics_device_dispatch_is_monitor_hdr(graphics_t *graphics, void *monitor);
bool obs_graphics_device_dispatch_is_monitor_hdr(graphics_t *graphics, void *monitor)
{
	return graphics->exports.device_is_monitor_hdr(graphics->device, monitor);
}

gs_texture_t *obs_graphics_device_dispatch_render_target(graphics_t *graphics);
gs_texture_t *obs_graphics_device_dispatch_render_target(graphics_t *graphics)
{
	return graphics->exports.device_get_render_target(graphics->device);
}

gs_zstencil_t *obs_graphics_device_dispatch_zstencil_target(graphics_t *graphics);
gs_zstencil_t *obs_graphics_device_dispatch_zstencil_target(graphics_t *graphics)
{
	return graphics->exports.device_get_zstencil_target(graphics->device);
}

void obs_graphics_device_dispatch_set_render_target_with_color_space(graphics_t *graphics, gs_texture_t *texture,
								     gs_zstencil_t *zstencil,
								     enum gs_color_space space);
void obs_graphics_device_dispatch_set_render_target_with_color_space(graphics_t *graphics, gs_texture_t *texture,
								     gs_zstencil_t *zstencil, enum gs_color_space space)
{
	graphics->exports.device_set_render_target_with_color_space(graphics->device, texture, zstencil, space);
}

void obs_graphics_device_dispatch_enable_framebuffer_srgb(graphics_t *graphics, bool enable);
void obs_graphics_device_dispatch_enable_framebuffer_srgb(graphics_t *graphics, bool enable)
{
	graphics->exports.device_enable_framebuffer_srgb(graphics->device, enable);
}

void obs_graphics_device_dispatch_stage_texture(graphics_t *graphics, gs_stagesurf_t *dst, gs_texture_t *src);
void obs_graphics_device_dispatch_stage_texture(graphics_t *graphics, gs_stagesurf_t *dst, gs_texture_t *src)
{
	graphics->exports.device_stage_texture(graphics->device, dst, src);
}

enum gs_color_space obs_graphics_device_dispatch_color_space(graphics_t *graphics);
enum gs_color_space obs_graphics_device_dispatch_color_space(graphics_t *graphics)
{
	return graphics->exports.device_get_color_space(graphics->device);
}

void obs_graphics_device_dispatch_debug_marker_begin(graphics_t *graphics, const char *markername,
						     const float color[4]);
void obs_graphics_device_dispatch_debug_marker_begin(graphics_t *graphics, const char *markername, const float color[4])
{
	graphics->exports.device_debug_marker_begin(graphics->device, markername, color);
}

void obs_graphics_device_dispatch_debug_marker_end(graphics_t *graphics);
void obs_graphics_device_dispatch_debug_marker_end(graphics_t *graphics)
{
	graphics->exports.device_debug_marker_end(graphics->device);
}

gs_effect_t *obs_graphics_device_dispatch_effect(graphics_t *graphics);
gs_effect_t *obs_graphics_device_dispatch_effect(graphics_t *graphics)
{
	return graphics->cur_effect;
}
