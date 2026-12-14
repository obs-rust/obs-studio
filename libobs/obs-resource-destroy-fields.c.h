#include "libobs/build/libobs-graphics.pch.h"

/* Only the private context layout, GPU memory table and device dispatch live
 * here. The Rust core decides their order and writes the validation log. */
graphics_t *obs_graphics_resource_destroy_context(void);
void obs_graphics_resource_destroy_log(const char *function);
void obs_graphics_resource_destroy_memory(graphics_t *graphics, void *resource);
void obs_graphics_resource_destroy_device(graphics_t *graphics, int kind, void *resource);

graphics_t *obs_graphics_resource_destroy_context(void)
{
	return gs_get_context();
}

void obs_graphics_resource_destroy_log(const char *function)
{
	blog(LOG_DEBUG, "%s: called while not in a graphics context", function);
}

void obs_graphics_resource_destroy_memory(graphics_t *graphics, void *resource)
{
	gs_memory_destroyed(graphics, resource); /* #6087 */
}

void obs_graphics_resource_destroy_device(graphics_t *graphics, int kind, void *resource)
{
	switch (kind) {
	case 0:
		graphics->exports.gs_texture_destroy(resource);
		break;
	case 1:
		graphics->exports.gs_voltexture_destroy(resource);
		break;
	case 2:
		graphics->exports.gs_stagesurface_destroy(resource);
		break;
	case 3:
		graphics->exports.gs_zstencil_destroy(resource);
		break;
	case 4:
		graphics->exports.gs_swapchain_destroy(resource);
		break;
	}
}
