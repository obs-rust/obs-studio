/* Test-only oracle: the original shaders, programs, texture units, buffers,
 * render targets, render state and drawing of libobs-opengl (obs-rust/obs-studio#7710), with their names changed. build.rs
 * copies them verbatim. The text of a shader goes through the original C
 * parser, as in gl_shaderparser.c. See gl_buffers.c for how the tests use this.
 *
 * This is the release build, which does not check calls made on every draw.
 * gl_shaders_checked.c builds this file again with those checks. */
#ifndef ORACLE_GL_PREFIX
#undef _DEBUG
#define ORACLE_GL_PREFIX oracle_gls_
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
#define device_samplerstate_create GLN(samplerstate_create)
#define gs_samplerstate_destroy GLN(samplerstate_destroy)
#define gl_init_face GLN(gl_init_face)
#define gl_copy_texture GLN(gl_copy_texture)
#define gl_create_buffer GLN(gl_create_buffer)
#define update_buffer GLN(update_buffer)
#define get_fbo GLN(get_fbo)
#define convert_sampler_info GLN(convert_sampler_info)
#define device_vertexshader_create GLN(vertexshader_create)
#define device_pixelshader_create GLN(pixelshader_create)
#define gs_shader_destroy GLN(shader_destroy)
#define gs_shader_get_num_params GLN(shader_get_num_params)
#define gs_shader_get_param_by_idx GLN(shader_get_param_by_idx)
#define gs_shader_get_param_by_name GLN(shader_get_param_by_name)
#define gs_shader_get_viewproj_matrix GLN(shader_get_viewproj_matrix)
#define gs_shader_get_world_matrix GLN(shader_get_world_matrix)
#define gs_shader_get_param_info GLN(shader_get_param_info)
#define gs_shader_set_bool GLN(shader_set_bool)
#define gs_shader_set_float GLN(shader_set_float)
#define gs_shader_set_int GLN(shader_set_int)
#define gs_shader_set_matrix3 GLN(shader_set_matrix3)
#define gs_shader_set_matrix4 GLN(shader_set_matrix4)
#define gs_shader_set_vec2 GLN(shader_set_vec2)
#define gs_shader_set_vec3 GLN(shader_set_vec3)
#define gs_shader_set_vec4 GLN(shader_set_vec4)
#define gs_shader_set_texture GLN(shader_set_texture)
#define gs_shader_set_val GLN(shader_set_val)
#define gs_shader_set_default GLN(shader_set_default)
#define gs_shader_set_next_sampler GLN(shader_set_next_sampler)
#define program_update_params GLN(program_update_params)
#define gs_program_create GLN(program_create)
#define gs_program_destroy GLN(program_destroy)
#define device_load_texture GLN(load_texture)
#define device_load_texture_srgb GLN(load_texture_srgb)
#define device_load_samplerstate GLN(load_samplerstate)
#define device_load_vertexshader GLN(load_vertexshader)
#define device_load_pixelshader GLN(load_pixelshader)
#define device_get_vertex_shader GLN(get_vertex_shader)
#define device_get_pixel_shader GLN(get_pixel_shader)
#define gl_shader_parse GLN(gl_shader_parse)
#define device_zstencil_create GLN(zstencil_create)
#define gs_zstencil_destroy GLN(zstencil_destroy)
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
#define load_vb_buffers GLN(load_vb_buffers)
#define device_get_color_space GLN(get_color_space)
#define device_get_height GLN(get_height)
#define device_get_render_target GLN(get_render_target)
#define device_get_zstencil_target GLN(get_zstencil_target)
#define device_set_render_target GLN(set_render_target)
#define device_set_render_target_with_color_space GLN(set_render_target_with_color_space)
#define device_set_cube_render_target GLN(set_cube_render_target)
#define device_enable_framebuffer_srgb GLN(enable_framebuffer_srgb)
#define device_framebuffer_srgb_enabled GLN(framebuffer_srgb_enabled)
#define device_begin_scene GLN(begin_scene)
#define device_clear GLN(clear)
#define device_set_cull_mode GLN(set_cull_mode)
#define device_get_cull_mode GLN(get_cull_mode)
#define device_enable_blending GLN(enable_blending)
#define device_enable_depth_test GLN(enable_depth_test)
#define device_enable_stencil_test GLN(enable_stencil_test)
#define device_enable_stencil_write GLN(enable_stencil_write)
#define device_enable_color GLN(enable_color)
#define device_blend_function GLN(blend_function)
#define device_blend_function_separate GLN(blend_function_separate)
#define device_blend_op GLN(blend_op)
#define device_depth_function GLN(depth_function)
#define device_stencil_function GLN(stencil_function)
#define device_stencil_op GLN(stencil_op)
#define device_set_viewport GLN(set_viewport)
#define device_get_viewport GLN(get_viewport)
#define device_set_scissor_rect GLN(set_scissor_rect)
#define device_ortho GLN(ortho)
#define device_frustum GLN(frustum)
#define device_projection_push GLN(projection_push)
#define device_projection_pop GLN(projection_pop)
#define device_debug_marker_begin GLN(debug_marker_begin)
#define device_debug_marker_end GLN(debug_marker_end)
#define device_draw GLN(device_draw)
#define gl_getclientsize GLN(client_size)
#define gs_get_effect GLN(get_effect)
#define gs_effect_update_params GLN(effect_update_params)
#define gs_matrix_get GLN(matrix_get)

#define shader_parse oracle_shader_parse
#define shader_sampler_convert oracle_shader_sampler_convert
#define get_shader_param_type oracle_get_shader_param_type
#define error_data_buildstring oracle_error_data_buildstring
#define cf_preprocessor_init oracle_cf_preprocessor_init
#define cf_preprocessor_free oracle_cf_preprocessor_free
#define cf_lexer_init oracle_cf_lexer_init
#define cf_lexer_free oracle_cf_lexer_free
#define strref_cmp oracle_strref_cmp
#define astrcmp_n oracle_astrcmp_n
#define dstr_copy oracle_dstr_copy
#define dstr_cat_dstr oracle_dstr_cat_dstr
#define dstr_cat_strref oracle_dstr_cat_strref
#define dstr_ncat oracle_dstr_ncat
#define dstr_printf oracle_dstr_printf
#define dstr_replace oracle_dstr_replace
#define matrix4_mul oracle_matrix4_mul
#define matrix4_transpose oracle_matrix4_transpose

#include "libobs-opengl/build/opengl.pch.h"
#include "libobs-opengl/gl-shaderparser.h"

#include "opengl-helpers.inc"
#include "opengl-textures.inc"
#include "opengl-texture2d.inc"
#include "opengl-texture3d.inc"
#include "opengl-texturecube.inc"
#include "gl-shaderparser.inc"
#include "opengl-units.inc"
#include "opengl-shader.inc"
#include "opengl-vertexbuffer.inc"
#include "opengl-indexbuffer.inc"
#include "opengl-zstencil.inc"
#include "opengl-drawing.inc"

static void (*log_line)(int level, const char *message);

void GLN(set_log)(void (*callback)(int level, const char *message));
struct gs_device *GLN(device_new)(void);
void GLN(device_free)(struct gs_device *device);
void GLN(set_raw_sampler)(struct gs_device *device, gs_samplerstate_t *sampler);
bool GLN(draw)(struct gs_device *device);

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

struct gs_device *GLN(device_new)(void)
{
	return bzalloc(sizeof(struct gs_device));
}

/* As device_destroy(). */
void GLN(device_free)(struct gs_device *device)
{
	while (device->first_program)
		gs_program_destroy(device->first_program);
	if (device->empty_vao)
		gl_delete_vertex_arrays(1, &device->empty_vao);
	da_free(device->proj_stack);
	bfree(device);
}

void GLN(set_raw_sampler)(struct gs_device *device, gs_samplerstate_t *sampler)
{
	device->raw_load_sampler = sampler;
}

/* Instead of load_vb_buffers(): what it would read from the vertex buffer. */
static void note_attribs(struct gs_program *program)
{
	struct gs_shader *shader = program->vertex_shader;

	gl_bind_vertex_array(0);
	for (size_t i = 0; i < shader->attribs.num; i++) {
		struct shader_attrib *attrib = shader->attribs.array + i;
		blog(LOG_DEBUG, "attribute %d %zu at %d", (int)attrib->type, attrib->index,
		     (int)program->attribs.array[i]);
	}
}

/* The part of device_draw() for the shaders. */
bool GLN(draw)(struct gs_device *device)
{
	struct gs_program *program;
	const bool vb = true;
#undef load_vb_buffers
#define load_vb_buffers(program, vb, ib) note_attribs(program)
#include "opengl-draw-program.inc"
	program_update_params(program);
	return true;

fail:
	return false;
}

/* What device_draw() calls in libobs. */
static gs_effect_t *(*host_get_effect)(void);
static void (*host_update_params)(gs_effect_t *effect);
static void (*host_get_matrix)(struct matrix4 *matrix);

void GLN(set_scene)(gs_effect_t *(*get_effect)(void), void (*update_params)(gs_effect_t *effect),
		    void (*get_matrix)(struct matrix4 *matrix));
void GLN(make_empty_vao)(struct gs_device *device);
gs_swapchain_t *GLN(swapchain_new)(struct gs_device *device, uint32_t width, uint32_t height);
void GLN(swapchain_free)(gs_swapchain_t *swap);
void GLN(set_swapchain)(struct gs_device *device, gs_swapchain_t *swap);
void GLN(leave_context)(struct gs_device *device);

void GLN(set_scene)(gs_effect_t *(*get_effect)(void), void (*update_params)(gs_effect_t *effect),
		    void (*get_matrix)(struct matrix4 *matrix))
{
	host_get_effect = get_effect;
	host_update_params = update_params;
	host_get_matrix = get_matrix;
}

gs_effect_t *gs_get_effect(void)
{
	return host_get_effect();
}

void gs_effect_update_params(gs_effect_t *effect)
{
	host_update_params(effect);
}

void gs_matrix_get(struct matrix4 *dst)
{
	host_get_matrix(dst);
}

void GLN(make_empty_vao)(struct gs_device *device)
{
	gl_gen_vertex_arrays(1, &device->empty_vao);
}

/* A swap chain without a window. */
gs_swapchain_t *GLN(swapchain_new)(struct gs_device *device, uint32_t width, uint32_t height)
{
	struct gs_swap_chain *swap = bzalloc(sizeof(*swap));
	swap->device = device;
	swap->info.cx = width;
	swap->info.cy = height;
	return swap;
}

void GLN(swapchain_free)(gs_swapchain_t *swap)
{
	bfree(swap);
}

void GLN(set_swapchain)(struct gs_device *device, gs_swapchain_t *swap)
{
	device->cur_swap = swap;
}

void gl_getclientsize(const struct gs_swap_chain *swap, uint32_t *width, uint32_t *height)
{
	*width = swap->info.cx;
	*height = swap->info.cy;
}

/* device_leave_context() of each platform, without the platform's part. */
void GLN(leave_context)(struct gs_device *device)
{
	device->cur_render_target = NULL;
	device->cur_zstencil_buffer = NULL;
	device->cur_vertex_buffer = NULL;
	device->cur_index_buffer = NULL;
	device->cur_swap = NULL;
	device->cur_fbo = NULL;
}
