/* libobs/graphics' macOS entry points (obs-rust/obs-studio#872). Included inside
 * graphics.c after its helpers; guarded by its own OS, no include guard. */

#ifdef __APPLE__
/** Platform specific functions */
gs_texture_t *gs_texture_create_from_iosurface(void *iosurf)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid_p("gs_texture_create_from_iosurface", iosurf))
		return NULL;
	if (!graphics->exports.device_texture_create_from_iosurface)
		return NULL;

	/* Imported: 0 bytes in the source profiler's GPU memory table (#6087). */
	return gs_memory_counted(graphics,
				 graphics->exports.device_texture_create_from_iosurface(graphics->device, iosurf), 0);
}

bool gs_texture_rebind_iosurface(gs_texture_t *texture, void *iosurf)
{
	graphics_t *graphics = thread_graphics;

	if (!gs_valid_p("gs_texture_rebind_iosurface", texture))
		return false;
	if (!graphics->exports.gs_texture_rebind_iosurface)
		return false;

	return graphics->exports.gs_texture_rebind_iosurface(texture, iosurf);
}

bool gs_shared_texture_available(void)
{
	if (!gs_valid("gs_shared_texture_available"))
		return false;

	return thread_graphics->exports.device_shared_texture_available();
}

gs_texture_t *gs_texture_open_shared(uint32_t handle)
{
	graphics_t *graphics = thread_graphics;
	if (!gs_valid("gs_texture_open_shared"))
		return NULL;

	if (graphics->exports.device_texture_open_shared)
		return gs_memory_counted(graphics,
					 graphics->exports.device_texture_open_shared(graphics->device, handle),
					 0); /* imported, #6087 */
	return NULL;
}

#endif
