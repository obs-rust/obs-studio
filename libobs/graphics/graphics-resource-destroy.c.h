#include "libobs/build/libobs-graphics.pch.h"

/* The extraction of the five resource destroy entry points from
 * graphics.c.h. It reaches this thread's context through gs_get_context()
 * and carries its own validator, so the reference group can compile it
 * without graphics.c.h's file-local thread_graphics and gs_valid(). The
 * bodies below are the originals. */
static bool resource_destroy_valid(const char *function)
{
	if (!gs_get_context()) {
		blog(LOG_DEBUG, "%s: called while not in a graphics context", function);
		return false;
	}
	return true;
}

#define thread_graphics gs_get_context()
#define gs_valid resource_destroy_valid

void gs_swapchain_destroy(gs_swapchain_t *swapchain)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_swapchain_destroy"))
		return;
	if (!swapchain)
		return;

	graphics->exports.gs_swapchain_destroy(swapchain);
}

void gs_texture_destroy(gs_texture_t *tex)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_texture_destroy"))
		return;
	if (!tex)
		return;

	gs_memory_destroyed(graphics, tex); /* #6087 */
	graphics->exports.gs_texture_destroy(tex);
}

void gs_voltexture_destroy(gs_texture_t *voltex)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_voltexture_destroy"))
		return;
	if (!voltex)
		return;

	gs_memory_destroyed(graphics, voltex); /* #6087 */
	graphics->exports.gs_voltexture_destroy(voltex);
}

void gs_stagesurface_destroy(gs_stagesurf_t *stagesurf)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid("gs_stagesurface_destroy"))
		return;
	if (!stagesurf)
		return;

	gs_memory_destroyed(graphics, stagesurf); /* #6087 */
	graphics->exports.gs_stagesurface_destroy(stagesurf);
}

void gs_zstencil_destroy(gs_zstencil_t *zstencil)
{
	if (!gs_valid("gs_zstencil_destroy"))
		return;
	if (!zstencil)
		return;

	gs_memory_destroyed(thread_graphics, zstencil); /* #6087 */
	thread_graphics->exports.gs_zstencil_destroy(zstencil);
}

#undef gs_valid
#undef thread_graphics
