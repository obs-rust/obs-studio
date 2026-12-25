/* Test-only oracle: the original vertex buffers, index buffers and GPU timers
 * of libobs-opengl (obs-rust/obs-studio#7710), with their names changed.
 * build.rs copies gl-helpers.c.h, gl-vertexbuffer.c.h, gl-indexbuffer.c.h and
 * the timer functions of gl-subsystem.c.h verbatim. They call GL through the
 * same glad pointers as the port, so a test can point both at a fake GL or at
 * a real one.
 *
 * This is the release build, which does not check calls made on every draw.
 * gl_buffers_checked.c builds this file again with those checks. */
#ifndef ORACLE_GL_PREFIX
#undef _DEBUG
#define ORACLE_GL_PREFIX oracle_gl_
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

#define get_fbo GLN(get_fbo)
#define gl_init_face GLN(init_face)
#define gl_copy_texture GLN(copy_texture)
#define gl_create_buffer GLN(create_buffer)
#define update_buffer GLN(update_buffer)
#define load_vb_buffers GLN(load_vb_buffers)
#define device_vertexbuffer_create GLN(vertexbuffer_create)
#define device_load_vertexbuffer GLN(load_vertexbuffer)
#define gs_vertexbuffer_destroy GLN(vertexbuffer_destroy)
#define gs_vertexbuffer_flush GLN(vertexbuffer_flush)
#define gs_vertexbuffer_flush_direct GLN(vertexbuffer_flush_direct)
#define gs_vertexbuffer_get_data GLN(vertexbuffer_get_data)
#define device_indexbuffer_create GLN(indexbuffer_create)
#define device_load_indexbuffer GLN(load_indexbuffer)
#define gs_indexbuffer_destroy GLN(indexbuffer_destroy)
#define gs_indexbuffer_flush GLN(indexbuffer_flush)
#define gs_indexbuffer_flush_direct GLN(indexbuffer_flush_direct)
#define gs_indexbuffer_get_data GLN(indexbuffer_get_data)
#define gs_indexbuffer_get_num_indices GLN(indexbuffer_get_num_indices)
#define gs_indexbuffer_get_type GLN(indexbuffer_get_type)
#define device_timer_create GLN(timer_create)
#define device_timer_range_create GLN(timer_range_create)
#define gs_timer_destroy GLN(timer_destroy)
#define gs_timer_begin GLN(timer_begin)
#define gs_timer_end GLN(timer_end)
#define gs_timer_get_data GLN(timer_get_data)
#define gs_timer_range_destroy GLN(timer_range_destroy)
#define gs_timer_range_begin GLN(timer_range_begin)
#define gs_timer_range_end GLN(timer_range_end)
#define gs_timer_range_get_data GLN(timer_range_get_data)

#include "libobs-opengl/build/opengl.pch.h"

#include "opengl-helpers.inc"
#include "opengl-vertexbuffer.inc"
#include "opengl-indexbuffer.inc"
#include "opengl-timers.inc"

static void (*log_line)(int level, const char *message);

void GLN(set_log)(void (*callback)(int level, const char *message));
struct gs_device *GLN(device_new)(bool timer_chain);
void GLN(device_free)(struct gs_device *device);
const void *GLN(device_loaded)(const struct gs_device *device, bool index_buffer);
bool GLN(load)(struct gs_vertex_buffer *vb, struct gs_index_buffer *ib, const int *types, const size_t *indexes,
	       const GLint *locations, size_t num);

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

/* gl_copy_texture() names it, and nothing here copies a texture. */
struct fbo_info *get_fbo(gs_texture_t *tex, uint32_t width, uint32_t height)
{
	(void)tex;
	(void)width;
	(void)height;
	return NULL;
}

struct gs_device *GLN(device_new)(bool timer_chain)
{
	struct gs_device *device = bzalloc(sizeof(*device));
	device->timer_chain = timer_chain;
	return device;
}

void GLN(device_free)(struct gs_device *device)
{
	da_free(device->timer_ranges);
	bfree(device);
}

const void *GLN(device_loaded)(const struct gs_device *device, bool index_buffer)
{
	return index_buffer ? (const void *)device->cur_index_buffer : (const void *)device->cur_vertex_buffer;
}

/* load_vb_buffers() for a program with these vertex shader inputs. */
bool GLN(load)(struct gs_vertex_buffer *vb, struct gs_index_buffer *ib, const int *types, const size_t *indexes,
	       const GLint *locations, size_t num)
{
	struct gs_shader shader = {0};
	struct gs_program program = {0};
	program.vertex_shader = &shader;
	for (size_t i = 0; i < num; i++) {
		struct shader_attrib attrib = {.index = indexes[i], .type = (enum attrib_type)types[i]};
		da_push_back(shader.attribs, &attrib);
		da_push_back(program.attribs, &locations[i]);
	}
	bool success = load_vb_buffers(&program, vb, ib);
	da_free(shader.attribs);
	da_free(program.attribs);
	return success;
}
