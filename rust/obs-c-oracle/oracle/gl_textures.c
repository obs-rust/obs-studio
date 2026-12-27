/* Test-only oracle: the original textures, samplers and staging surfaces of
 * libobs-opengl (obs-rust/obs-studio#7710), with their names changed. build.rs
 * copies them verbatim. See gl_buffers.c for how the tests use them.
 *
 * This is the release build, which does not check calls made on every draw.
 * gl_textures_checked.c builds this file again with those checks. */
#ifndef ORACLE_GL_PREFIX
#undef _DEBUG
#define ORACLE_GL_PREFIX oracle_glt_
#endif

#include "util/base.h"
#include <stdarg.h>
#include <stdio.h>

#define ORACLE_GL_PASTE_(prefix, name) prefix##name
#define ORACLE_GL_PASTE(prefix, name) ORACLE_GL_PASTE_(prefix, name)
#define GLN(name) ORACLE_GL_PASTE(ORACLE_GL_PREFIX, name)

#undef blog
#define blog GLN(blog)
#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
void blog(int level, const char *format, ...);

#define device_texture_create GLN(texture_create)
#define device_voltexture_create GLN(voltexture_create)
#define device_cubetexture_create GLN(cubetexture_create)
#define gs_texture_destroy GLN(texture_destroy)
#define gs_cubetexture_destroy GLN(cubetexture_destroy)
#define gs_voltexture_destroy GLN(voltexture_destroy)
#define gs_texture_get_width GLN(texture_get_width)
#define gs_texture_get_height GLN(texture_get_height)
#define gs_texture_get_color_format GLN(texture_get_color_format)
#define gs_cubetexture_get_color_format GLN(cubetexture_get_color_format)
#define gs_cubetexture_get_size GLN(cubetexture_get_size)
#define device_forget_texture GLN(forget_texture)
#define device_get_texture_type GLN(get_texture_type)
#define gs_texture_is_rect GLN(texture_is_rect)
#define gs_texture_get_obj GLN(texture_get_obj)
#define gs_texture_map GLN(texture_map)
#define gs_texture_unmap GLN(texture_unmap)
#define device_copy_texture GLN(copy_texture)
#define device_copy_texture_region GLN(copy_texture_region)
#define device_stagesurface_create GLN(stagesurface_create)
#define gs_stagesurface_destroy GLN(stagesurface_destroy)
#define gs_stagesurface_get_width GLN(stagesurface_get_width)
#define gs_stagesurface_get_height GLN(stagesurface_get_height)
#define gs_stagesurface_get_color_format GLN(stagesurface_get_color_format)
#define gs_stagesurface_map GLN(stagesurface_map)
#define gs_stagesurface_unmap GLN(stagesurface_unmap)
#define device_stage_texture GLN(stage_texture)
#define device_stage_texture_macos GLN(stage_texture_macos)
#define device_samplerstate_create GLN(samplerstate_create)
#define gs_samplerstate_destroy GLN(samplerstate_destroy)
#define gl_init_face GLN(gl_init_face)
#define gl_copy_texture GLN(gl_copy_texture)
#define gl_create_buffer GLN(gl_create_buffer)
#define update_buffer GLN(update_buffer)
#define get_fbo GLN(get_fbo)
#define convert_sampler_info GLN(convert_sampler_info)
#define gl_stagesurface_fence_ready_nonblocking GLN(gl_stagesurface_fence_ready_nonblocking)

#include "libobs-opengl/build/opengl.pch.h"

void device_stage_texture_macos(gs_device_t *device, gs_stagesurf_t *dst, gs_texture_t *src);

#include "opengl-helpers.inc"
#include "opengl-textures.inc"
#include "opengl-texture2d.inc"
#include "opengl-texture3d.inc"
#include "opengl-texturecube.inc"
#include "opengl-stagesurf.inc"

/* The variant for macOS, built on every host. */
#undef device_stage_texture
#define device_stage_texture device_stage_texture_macos
#include "opengl-stage-macos.inc"

static void (*log_line)(int level, const char *message);

void GLN(set_log)(void (*callback)(int level, const char *message));
struct gs_device *GLN(device_new)(int copy_type);
void GLN(device_free)(struct gs_device *device);

void GLN(set_log)(void (*callback)(int level, const char *message))
{
	log_line = callback;
}

void blog(int level, const char *format, ...)
{
	char message[512];
	va_list args;
	va_start(args, format);
	vsnprintf(message, sizeof(message), format, args);
	va_end(args);
	if (log_line)
		log_line(level, message);
}

struct gs_device *GLN(device_new)(int copy_type)
{
	struct gs_device *device = bzalloc(sizeof(*device));
	device->copy_type = (enum copy_type)copy_type;
	return device;
}

void GLN(device_free)(struct gs_device *device)
{
	bfree(device);
}

/* What drawing to a texture does to the device: its framebuffer becomes the
 * device's (set_current_fbo), which the port's tests have no use for. */
void GLN(use_texture_fbo)(struct gs_device *device, gs_texture_t *tex);
bool GLN(device_has_fbo)(const struct gs_device *device);

void GLN(use_texture_fbo)(struct gs_device *device, gs_texture_t *tex)
{
	device->cur_fbo = tex->fbo;
}

bool GLN(device_has_fbo)(const struct gs_device *device)
{
	return device->cur_fbo != NULL;
}
