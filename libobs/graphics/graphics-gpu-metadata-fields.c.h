#include "libobs/build/libobs-graphics.pch.h"

/* Private layout/dispatch only. Rust checks context before any field access. */
graphics_t *obs_graphics_gpu_metadata_context(void);
graphics_t *obs_graphics_gpu_metadata_context(void)
{
	return gs_get_context();
}

void obs_graphics_gpu_metadata_debug(const char *function);
void obs_graphics_gpu_metadata_debug(const char *function)
{
	blog(LOG_DEBUG, "%s: called while not in a graphics context", function);
}

bool obs_graphics_gpu_metadata_has_driver_version(graphics_t *graphics);
bool obs_graphics_gpu_metadata_has_driver_version(graphics_t *graphics)
{
	return graphics->exports.gpu_get_driver_version != NULL;
}

const char *obs_graphics_gpu_metadata_driver_version(graphics_t *graphics);
const char *obs_graphics_gpu_metadata_driver_version(graphics_t *graphics)
{
	return graphics->exports.gpu_get_driver_version();
}

bool obs_graphics_gpu_metadata_has_renderer(graphics_t *graphics);
bool obs_graphics_gpu_metadata_has_renderer(graphics_t *graphics)
{
	return graphics->exports.gpu_get_renderer != NULL;
}

const char *obs_graphics_gpu_metadata_renderer(graphics_t *graphics);
const char *obs_graphics_gpu_metadata_renderer(graphics_t *graphics)
{
	return graphics->exports.gpu_get_renderer();
}

bool obs_graphics_gpu_metadata_has_dmem(graphics_t *graphics);
bool obs_graphics_gpu_metadata_has_dmem(graphics_t *graphics)
{
	return graphics->exports.gpu_get_dmem != NULL;
}

uint64_t obs_graphics_gpu_metadata_dmem(graphics_t *graphics);
uint64_t obs_graphics_gpu_metadata_dmem(graphics_t *graphics)
{
	return graphics->exports.gpu_get_dmem();
}

bool obs_graphics_gpu_metadata_has_smem(graphics_t *graphics);
bool obs_graphics_gpu_metadata_has_smem(graphics_t *graphics)
{
	return graphics->exports.gpu_get_smem != NULL;
}

uint64_t obs_graphics_gpu_metadata_smem(graphics_t *graphics);
uint64_t obs_graphics_gpu_metadata_smem(graphics_t *graphics)
{
	return graphics->exports.gpu_get_smem();
}
