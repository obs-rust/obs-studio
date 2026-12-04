#include "libobs/build/libobs.pch.h"

/* Private layout access only. Validation and dispatch remain in Rust. */
graphics_t *obs_cubetexture_access_context(void);
graphics_t *obs_cubetexture_access_context(void)
{
	return gs_get_context();
}
void obs_cubetexture_access_debug(const char *function, const char *reason);
void obs_cubetexture_access_debug(const char *function, const char *reason)
{
	blog(LOG_DEBUG, "%s: %s", function, reason);
}
uint32_t (*obs_cubetexture_access_size_field(graphics_t *graphics))(const gs_texture_t *);
uint32_t (*obs_cubetexture_access_size_field(graphics_t *graphics))(const gs_texture_t *)
{
	return graphics->exports.gs_cubetexture_get_size;
}
/* Rust calls the destroy it gets here; this one reports the texture to the
 * source profiler's GPU memory table first (#6087). */
static void obs_cubetexture_access_destroy(gs_texture_t *texture)
{
	graphics_t *graphics = gs_get_context();
	gs_memory_destroyed(graphics, texture);
	graphics->exports.gs_cubetexture_destroy(texture);
}
void (*obs_cubetexture_access_destroy_field(graphics_t *graphics))(gs_texture_t *);
void (*obs_cubetexture_access_destroy_field(graphics_t *graphics))(gs_texture_t *)
{
	/* The device's own while nothing counts (no hook, as in the oracle). */
	if (!graphics->memory_hook || !graphics->exports.gs_cubetexture_destroy)
		return graphics->exports.gs_cubetexture_destroy;
	return obs_cubetexture_access_destroy;
}
enum gs_color_format (*obs_cubetexture_access_format_field(graphics_t *graphics))(const gs_texture_t *);
enum gs_color_format (*obs_cubetexture_access_format_field(graphics_t *graphics))(const gs_texture_t *)
{
	return graphics->exports.gs_cubetexture_get_color_format;
}
