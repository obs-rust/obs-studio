/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>
    Copyright (C) 2014 by Zachary Lund <admin@computerquip.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs-opengl/build/opengl.pch.h"

/* Goofy Windows.h macros need to be removed */
#ifdef near
#undef near
#endif
#ifdef far
#undef far
#endif

/* #define SHOW_ALL_GL_MESSAGES */

#ifdef _DEBUG

static void APIENTRY gl_debug_proc(GLenum source, GLenum type, GLuint id, GLenum severity, GLsizei length,
				   const GLchar *message, const GLvoid *data)
{
	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(data);

	char *source_str, *type_str, *severity_str;

/* frames can get a bit too much spam with irrelevant/insignificant opengl
 * debug messages */
#ifndef SHOW_ALL_GL_MESSAGES
	if (type > GL_DEBUG_TYPE_PORTABILITY && severity != GL_DEBUG_SEVERITY_HIGH) {
		return;
	}
#endif

	switch (source) {
	case GL_DEBUG_SOURCE_API:
		source_str = "API";
		break;
	case GL_DEBUG_SOURCE_WINDOW_SYSTEM:
		source_str = "Window System";
		break;
	case GL_DEBUG_SOURCE_SHADER_COMPILER:
		source_str = "Shader Compiler";
		break;
	case GL_DEBUG_SOURCE_THIRD_PARTY:
		source_str = "Third Party";
		break;
	case GL_DEBUG_SOURCE_APPLICATION:
		source_str = "Application";
		break;
	case GL_DEBUG_SOURCE_OTHER:
		source_str = "Other";
		break;
	default:
		source_str = "Unknown";
	}

	switch (type) {
	case GL_DEBUG_TYPE_ERROR:
		type_str = "Error";
		break;
	case GL_DEBUG_TYPE_DEPRECATED_BEHAVIOR:
		type_str = "Deprecated Behavior";
		break;
	case GL_DEBUG_TYPE_UNDEFINED_BEHAVIOR:
		type_str = "Undefined Behavior";
		break;
	case GL_DEBUG_TYPE_PORTABILITY:
		type_str = "Portability";
		break;
	case GL_DEBUG_TYPE_PERFORMANCE:
		type_str = "Performance";
		break;
	case GL_DEBUG_TYPE_OTHER:
		type_str = "Other";
		break;
	default:
		type_str = "Unknown";
	}

	switch (severity) {
	case GL_DEBUG_SEVERITY_HIGH:
		severity_str = "High";
		break;
	case GL_DEBUG_SEVERITY_MEDIUM:
		severity_str = "Medium";
		break;
	case GL_DEBUG_SEVERITY_LOW:
		severity_str = "Low";
		break;
	case GL_DEBUG_SEVERITY_NOTIFICATION:
		severity_str = "Notification";
		break;
	default:
		severity_str = "Unknown";
	}

	blog(LOG_DEBUG, "[%s][%s]{%s}: %.*s", source_str, type_str, severity_str, length, message);
}

static void gl_enable_debug(void)
{
	if (GLAD_GL_VERSION_4_3) {
		glDebugMessageCallback(gl_debug_proc, NULL);
		gl_enable(GL_DEBUG_OUTPUT);
	} else if (GLAD_GL_ARB_debug_output) {
		glDebugMessageCallbackARB(gl_debug_proc, NULL);
	} else {
		blog(LOG_DEBUG, "Failed to set GL debug callback as it is "
				"not supported.");
	}
}
#else
static void gl_enable_debug(void) {}
#endif

static bool gl_init_extensions(struct gs_device *device)
{
	if (!GLAD_GL_VERSION_3_3) {
		blog(LOG_ERROR, "obs-studio requires OpenGL version 3.3 or higher.");
		return false;
	}

	gl_enable_debug();

	if (!GLAD_GL_EXT_texture_sRGB_decode) {
		blog(LOG_ERROR, "OpenGL extension EXT_texture_sRGB_decode "
				"is required.");
		return false;
	}

	gl_enable(GL_TEXTURE_CUBE_MAP_SEAMLESS);

	if (GLAD_GL_VERSION_4_3 || GLAD_GL_ARB_copy_image)
		device->copy_type = COPY_TYPE_ARB;
	else if (GLAD_GL_NV_copy_image)
		device->copy_type = COPY_TYPE_NV;
	else
		device->copy_type = COPY_TYPE_FBO_BLIT;

	return true;
}

static void clear_textures(struct gs_device *device)
{
	GLenum i;
	for (i = 0; i < GS_MAX_TEXTURES; i++) {
		if (device->cur_textures[i]) {
			gl_active_texture(GL_TEXTURE0 + i);
			gl_bind_texture(device->cur_textures[i]->gl_target, 0);
			device->cur_textures[i] = NULL;
		}
	}
}

void convert_sampler_info(struct gs_sampler_state *sampler, const struct gs_sampler_info *info)
{
	GLint max_anisotropy_max;
	convert_filter(info->filter, &sampler->min_filter, &sampler->mag_filter);
	sampler->address_u = convert_address_mode(info->address_u);
	sampler->address_v = convert_address_mode(info->address_v);
	sampler->address_w = convert_address_mode(info->address_w);
	sampler->max_anisotropy = info->max_anisotropy;
	vec4_from_rgba(&sampler->border_color, info->border_color);

	max_anisotropy_max = 1;
	if (GLAD_GL_EXT_texture_filter_anisotropic) {
		glGetIntegerv(GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT, &max_anisotropy_max);
		gl_success("glGetIntegerv(GL_MAX_TEXTURE_MAX_ANISOTROPY_EXT)");
	}

	if (1 <= sampler->max_anisotropy && sampler->max_anisotropy <= max_anisotropy_max)
		return;

	if (sampler->max_anisotropy < 1)
		sampler->max_anisotropy = 1;
	else if (sampler->max_anisotropy > max_anisotropy_max)
		sampler->max_anisotropy = max_anisotropy_max;

	blog(LOG_DEBUG,
	     "convert_sampler_info: 1 <= max_anisotropy <= "
	     "%d violated, selected: %d, set: %d",
	     max_anisotropy_max, info->max_anisotropy, sampler->max_anisotropy);
}

const char *device_get_name(void)
{
	return "OpenGL";
}

int device_get_type(void)
{
	return GS_DEVICE_OPENGL;
}

const char *device_preprocessor_name(void)
{
	return "_OPENGL";
}

const char *gpu_get_driver_version(void)
{
	return ((const char *)glGetString(GL_VERSION));
}

const char *gpu_get_renderer(void)
{
	return ((const char *)glGetString(GL_RENDERER));
}

// Get the amount of dedicated GDDR memory, aka VRAM, in units of kilobytes.
uint64_t gpu_get_dmem(void)
{
	GLint dmem = 0;
	glGetIntegerv(GL_GPU_MEMORY_INFO_DEDICATED_VIDMEM_NVX, &dmem);

	/* GLint is signed, however it makes little sense to have "negative" amounts of GPU memory. Check on this, clamp to
	 * 0 if so, and cast to an unsigned value explicitly.
	 */
	if (dmem < 0) {
		dmem = 0;
	}

	return (uint64_t)dmem;
}

// Get the amount of CPU memory shared by the GPU, in units of kilobytes.
uint64_t gpu_get_smem(void)
{
	GLint dmem, total_mem = 0;
	glGetIntegerv(GL_GPU_MEMORY_INFO_DEDICATED_VIDMEM_NVX, &dmem);
	glGetIntegerv(GL_GPU_MEMORY_INFO_TOTAL_AVAILABLE_MEMORY_NVX, &total_mem);

	/* GLint is signed, however it makes little sense to have "negative" amounts of GPU memory. Check on this, clamp to
	 * 0 if so, and cast to an unsigned value explicitly.
	 */
	if (dmem < 0) {
		dmem = 0;
	}
	if (total_mem < 0) {
		total_mem = 0;
	}

	return (uint64_t)total_mem - (uint64_t)dmem;
}

int device_create(gs_device_t **p_device, uint32_t adapter)
{
	struct gs_device *device = bzalloc(sizeof(struct gs_device));
	int errorcode = GS_ERROR_FAIL;

	blog(LOG_INFO, "---------------------------------");
	blog(LOG_INFO, "Initializing OpenGL...");

	device->plat = gl_platform_create(device, adapter);
	if (!device->plat)
		goto fail;

	const char *glVendor = (const char *)glGetString(GL_VENDOR);
	const char *glRenderer = (const char *)glGetString(GL_RENDERER);

	blog(LOG_INFO, "Loading up OpenGL on adapter %s %s", glVendor, glRenderer);

	if (!gl_init_extensions(device)) {
		errorcode = GS_ERROR_NOT_SUPPORTED;
		goto fail;
	}

	const char *glVersion = (const char *)glGetString(GL_VERSION);
	const char *glShadingLanguage = (const char *)glGetString(GL_SHADING_LANGUAGE_VERSION);

	blog(LOG_INFO,
	     "OpenGL loaded successfully, version %s, shading "
	     "language %s",
	     glVersion, glShadingLanguage);

	GLint timestamp_bits = 0;
	glGetQueryiv(GL_TIMESTAMP, GL_QUERY_COUNTER_BITS, &timestamp_bits);
	gl_success("glGetQueryiv(GL_TIMESTAMP)");
	const char *force_chain = getenv("OBS_GL_TIMER_ELAPSED");
	const bool forced = force_chain && *force_chain && strcmp(force_chain, "0") != 0;
	device->timer_chain = forced || timestamp_bits <= 0;
	if (device->timer_chain)
		blog(LOG_INFO, "OpenGL GPU timers: chained time-elapsed queries (%s)",
		     forced ? "OBS_GL_TIMER_ELAPSED is set" : "the driver has no timestamp queries");
	else
		blog(LOG_INFO, "OpenGL GPU timers: timestamp queries (%d bits)", timestamp_bits);

	GLint max_texture_size = 0;
	glGetIntegerv(GL_MAX_TEXTURE_SIZE, &max_texture_size);
	if (gl_success("glGetIntegerv(GL_MAX_TEXTURE_SIZE)") && max_texture_size > 0)
		device->max_texture_size = (uint32_t)max_texture_size;

	gl_enable(GL_CULL_FACE);
	gl_gen_vertex_arrays(1, &device->empty_vao);

	struct gs_sampler_info raw_load_info;
	raw_load_info.filter = GS_FILTER_POINT;
	raw_load_info.address_u = GS_ADDRESS_BORDER;
	raw_load_info.address_v = GS_ADDRESS_BORDER;
	raw_load_info.address_w = GS_ADDRESS_BORDER;
	raw_load_info.max_anisotropy = 1;
	raw_load_info.border_color = 0;
	device->raw_load_sampler = device_samplerstate_create(device, &raw_load_info);

	gl_clear_context(device);
	device->cur_swap = NULL;

#ifdef _WIN32
	blog(LOG_INFO, "Warning: The OpenGL renderer is currently in use.  "
		       "On windows, the OpenGL renderer can decrease "
		       "capture performance due to the lack of specific "
		       "features used to maximize capture performance.  "
		       "The Direct3D 11 renderer is recommended instead.");
#endif

	*p_device = device;
	return GS_SUCCESS;

fail:
	blog(LOG_ERROR, "device_create (GL) failed");
	bfree(device);

	*p_device = NULL;
	return errorcode;
}

void device_destroy(gs_device_t *device)
{
	if (device) {
		while (device->first_program)
			gs_program_destroy(device->first_program);
		device->cur_program = NULL;
		device->cur_program_obj = 0;

		gs_samplerstate_destroy(device->raw_load_sampler);
		device->raw_load_sampler = NULL;
		gl_delete_vertex_arrays(1, &device->empty_vao);

		da_free(device->proj_stack);
		da_free(device->timer_ranges);
		gl_platform_destroy(device->plat);
		bfree(device);
	}
}

gs_swapchain_t *device_swapchain_create(gs_device_t *device, const struct gs_init_data *info)
{
	struct gs_swap_chain *swap = bzalloc(sizeof(struct gs_swap_chain));

	swap->device = device;
	swap->info = *info;
	swap->wi = gl_windowinfo_create(info);
	if (!swap->wi) {
		blog(LOG_ERROR, "device_swapchain_create (GL) failed");
		gs_swapchain_destroy(swap);
		return NULL;
	}

	if (!gl_platform_init_swapchain(swap)) {
		blog(LOG_ERROR, "gl_platform_init_swapchain  failed");
		gs_swapchain_destroy(swap);
		return NULL;
	}

	return swap;
}

void device_resize(gs_device_t *device, uint32_t cx, uint32_t cy)
{
	/* GL automatically resizes the device, so it doesn't do much */
	if (device->cur_swap) {
		device->cur_swap->info.cx = cx;
		device->cur_swap->info.cy = cy;
	} else {
		blog(LOG_WARNING, "device_resize (GL): No active swap");
	}

	gl_update(device);
}

enum gs_color_space device_get_color_space(gs_device_t *device)
{
	return device->cur_color_space;
}

void device_update_color_space(gs_device_t *device)
{
	if (!device->cur_swap)
		blog(LOG_WARNING, "device_display_change (GL): No active swap");
}

void device_get_size(const gs_device_t *device, uint32_t *cx, uint32_t *cy)
{
	if (device->cur_swap) {
		*cx = device->cur_swap->info.cx;
		*cy = device->cur_swap->info.cy;
	} else {
		blog(LOG_WARNING, "device_get_size (GL): No active swap");
		*cx = 0;
		*cy = 0;
	}
}

uint32_t device_get_width(const gs_device_t *device)
{
	if (device->cur_swap) {
		return device->cur_swap->info.cx;
	} else {
		blog(LOG_WARNING, "device_get_width (GL): No active swap");
		return 0;
	}
}

uint32_t device_get_height(const gs_device_t *device)
{
	if (device->cur_swap) {
		return device->cur_swap->info.cy;
	} else {
		blog(LOG_WARNING, "device_get_height (GL): No active swap");
		return 0;
	}
}

static GLuint create_gl_sampler(const struct gs_sampler_state *ss, GLint min_filter, GLint decode)
{
	GLuint obj = 0;

	if (!gl_gen_samplers(1, &obj) || !obj)
		return 0;

	glSamplerParameteri(obj, GL_TEXTURE_MIN_FILTER, min_filter);
	gl_success("glSamplerParameteri (MIN_FILTER)");
	glSamplerParameteri(obj, GL_TEXTURE_MAG_FILTER, ss->mag_filter);
	gl_success("glSamplerParameteri (MAG_FILTER)");
	glSamplerParameteri(obj, GL_TEXTURE_WRAP_S, ss->address_u);
	gl_success("glSamplerParameteri (WRAP_S)");
	glSamplerParameteri(obj, GL_TEXTURE_WRAP_T, ss->address_v);
	gl_success("glSamplerParameteri (WRAP_T)");
	glSamplerParameteri(obj, GL_TEXTURE_WRAP_R, ss->address_w);
	gl_success("glSamplerParameteri (WRAP_R)");
	glSamplerParameteri(obj, GL_TEXTURE_SRGB_DECODE_EXT, decode);
	gl_success("glSamplerParameteri (SRGB_DECODE)");

	if (ss->address_u == GL_CLAMP_TO_BORDER || ss->address_v == GL_CLAMP_TO_BORDER ||
	    ss->address_w == GL_CLAMP_TO_BORDER) {
		glSamplerParameterfv(obj, GL_TEXTURE_BORDER_COLOR, ss->border_color.ptr);
		gl_success("glSamplerParameterfv (BORDER_COLOR)");
	}

	if (GLAD_GL_EXT_texture_filter_anisotropic) {
		glSamplerParameteri(obj, GL_TEXTURE_MAX_ANISOTROPY_EXT, ss->max_anisotropy);
		gl_success("glSamplerParameteri (MAX_ANISOTROPY)");
	}

	return obj;
}

gs_samplerstate_t *device_samplerstate_create(gs_device_t *device, const struct gs_sampler_info *info)
{
	struct gs_sampler_state *sampler;

	sampler = bzalloc(sizeof(struct gs_sampler_state));
	sampler->device = device;
	sampler->ref = 1;

	convert_sampler_info(sampler, info);
	sampler->objs[0][0] = create_gl_sampler(sampler, sampler->min_filter, GL_SKIP_DECODE_EXT);
	if (!sampler->objs[0][0]) {
		samplerstate_release(sampler);
		return NULL;
	}

	return sampler;
}

gs_timer_t *device_timer_create(gs_device_t *device)
{
	struct gs_timer *timer;

	GLuint queries[2] = {0, 0};
	if (!device->timer_chain) {
		gl_clear_errors();
		glGenQueries(2, queries);
		if (!gl_success("glGenQueries"))
			return NULL;
	}

	timer = bzalloc(sizeof(struct gs_timer));
	timer->device = device;
	timer->queries[0] = queries[0];
	timer->queries[1] = queries[1];
	timer->end = SIZE_MAX;

	return timer;
}

gs_timer_range_t *device_timer_range_create(gs_device_t *device)
{
	struct gs_timer_range *range = bzalloc(sizeof(struct gs_timer_range));
	range->device = device;
	da_push_back(device->timer_ranges, &range);
	return range;
}

enum gs_texture_type device_get_texture_type(const gs_texture_t *texture)
{
	return texture->type;
}

static void strip_mipmap_filter(GLint *filter)
{
	switch (*filter) {
	case GL_NEAREST:
	case GL_LINEAR:
		return;
	case GL_NEAREST_MIPMAP_NEAREST:
	case GL_NEAREST_MIPMAP_LINEAR:
		*filter = GL_NEAREST;
		return;
	case GL_LINEAR_MIPMAP_NEAREST:
	case GL_LINEAR_MIPMAP_LINEAR:
		*filter = GL_LINEAR;
		return;
	}
	*filter = GL_NEAREST;
}

static GLuint get_sampler_obj(gs_samplerstate_t *ss, const gs_texture_t *tex, GLint decode)
{
	if (!ss)
		return 0;

	int srgb_idx = (decode == GL_DECODE_EXT) ? 1 : 0;
	int rect_idx = 0;
	GLint min_filter = ss->min_filter;

	if (tex && tex->gl_target == GL_TEXTURE_RECTANGLE) {
		strip_mipmap_filter(&min_filter);
		if (min_filter != ss->min_filter)
			rect_idx = 1;
	}

	if (!ss->objs[rect_idx][srgb_idx])
		ss->objs[rect_idx][srgb_idx] = create_gl_sampler(ss, min_filter, decode);

	return ss->objs[rect_idx][srgb_idx];
}

static bool device_bind_sampler_unit(gs_device_t *device, GLuint unit, GLuint sampler_obj)
{
	if (unit >= GS_MAX_TEXTURES)
		return false;

	if (device->cur_bound_samplers[unit] == sampler_obj)
		return true;

	if (!gl_bind_sampler(unit, sampler_obj))
		return false;

	device->cur_bound_samplers[unit] = sampler_obj;
	return true;
}

static inline bool apply_swizzle(struct gs_texture *tex)
{
	if (tex->format == GS_A8) {
		bool success = true;
		if (!gl_tex_param_i(tex->gl_target, GL_TEXTURE_SWIZZLE_R, GL_ONE))
			success = false;
		if (!gl_tex_param_i(tex->gl_target, GL_TEXTURE_SWIZZLE_G, GL_ONE))
			success = false;
		if (!gl_tex_param_i(tex->gl_target, GL_TEXTURE_SWIZZLE_B, GL_ONE))
			success = false;
		if (!gl_tex_param_i(tex->gl_target, GL_TEXTURE_SWIZZLE_A, GL_RED))
			success = false;
		return success;
	}
	return true;
}

static inline struct gs_shader_param *get_texture_param(gs_device_t *device, int unit)
{
	struct gs_shader *shader = device->cur_pixel_shader;
	size_t i;

	for (i = 0; i < shader->params.num; i++) {
		struct gs_shader_param *param = shader->params.array + i;
		if (param->type == GS_SHADER_PARAM_TEXTURE) {
			if (param->texture_id == unit)
				return param;
		}
	}

	return NULL;
}

static void device_load_texture_internal(gs_device_t *device, gs_texture_t *tex, int unit, GLint decode)
{
	struct gs_shader_param *param;
	struct gs_sampler_state *sampler;
	struct gs_texture *cur_tex;

	/* need a pixel shader to properly bind textures */
	if (!device->cur_pixel_shader || unit < 0 || unit >= GS_MAX_TEXTURES)
		goto fail;

	cur_tex = device->cur_textures[unit];
	param = get_texture_param(device, unit);
	device->cur_texture_decode[unit] = decode;

	if (cur_tex == tex) {
		if (!tex || !param)
			return;

		param->texture = tex;

		if (param->sampler_id == (size_t)-1)
			sampler = device->raw_load_sampler;
		else if (param->sampler_id < GS_MAX_TEXTURES)
			sampler = device->cur_samplers[param->sampler_id];
		else
			sampler = NULL;

		GLuint sampler_obj = get_sampler_obj(sampler, tex, decode);
		if (sampler && !sampler_obj)
			goto fail;
		if (!device_bind_sampler_unit(device, (GLuint)unit, sampler_obj))
			goto fail;

		if (!sampler_obj && tex->srgb_decode != decode) {
			if (!gl_active_texture((GLenum)(GL_TEXTURE0 + unit)))
				goto fail;
			if (!gl_bind_texture(tex->gl_target, tex->texture))
				goto fail;
			if (!gl_tex_param_i(tex->gl_target, GL_TEXTURE_SRGB_DECODE_EXT, decode))
				goto fail;
			tex->srgb_decode = decode;
		}

		return;
	}

	if (!gl_active_texture((GLenum)(GL_TEXTURE0 + unit)))
		goto fail;

	/* the target for the previous text may not be the same as the
	 * next texture, so unbind the previous texture first to be safe */
	if (cur_tex && (!tex || cur_tex->gl_target != tex->gl_target))
		gl_bind_texture(cur_tex->gl_target, 0);

	device->cur_textures[unit] = tex;
	if (!param)
		return;

	param->texture = tex;

	if (!tex)
		return;

	if (param->sampler_id == (size_t)-1)
		sampler = device->raw_load_sampler;
	else if (param->sampler_id < GS_MAX_TEXTURES)
		sampler = device->cur_samplers[param->sampler_id];
	else
		sampler = NULL;

	if (!gl_bind_texture(tex->gl_target, tex->texture))
		goto fail;

	if (tex->format == GS_A8 && !tex->swizzle_applied) {
		if (!apply_swizzle(tex))
			goto fail;
		tex->swizzle_applied = true;
	}

	GLuint sampler_obj = get_sampler_obj(sampler, tex, decode);
	if (sampler && !sampler_obj)
		goto fail;
	if (!device_bind_sampler_unit(device, (GLuint)unit, sampler_obj))
		goto fail;

	if (!sampler_obj && tex->srgb_decode != decode) {
		if (!gl_tex_param_i(tex->gl_target, GL_TEXTURE_SRGB_DECODE_EXT, decode))
			goto fail;
		tex->srgb_decode = decode;
	}

	return;

fail:
	blog(LOG_ERROR, "device_load_texture (GL) failed");
}

void device_load_texture(gs_device_t *device, gs_texture_t *tex, int unit)
{
	device_load_texture_internal(device, tex, unit, GL_SKIP_DECODE_EXT);
}

void device_load_texture_srgb(gs_device_t *device, gs_texture_t *tex, int unit)
{
	device_load_texture_internal(device, tex, unit, GL_DECODE_EXT);
}

void device_forget_texture(gs_device_t *device, const gs_texture_t *tex)
{
	/* a texture that was given up before it had its device */
	if (!device)
		return;

	/* GL itself unbinds a texture that is deleted */
	for (size_t i = 0; i < GS_MAX_TEXTURES; i++) {
		if (device->cur_textures[i] == tex)
			device->cur_textures[i] = NULL;
	}

	/* A shader keeps its textures while another one is loaded, and draws
	 * with them when it is loaded again. */
	for (struct gs_shader *shader = device->first_shader; shader; shader = shader->next) {
		for (size_t i = 0; i < shader->params.num; i++) {
			if (shader->params.array[i].texture == tex)
				shader->params.array[i].texture = NULL;
		}
	}

	/* The current render target: its framebuffer goes with it, and GL
	 * binds the default one in its place, without the depth buffer the
	 * caller still owns (#8040). */
	if (device->cur_render_target == tex) {
		device->cur_render_target = NULL;
		device->cur_render_side = 0;
		device->cur_zstencil_buffer = NULL;
	}
	if (tex->fbo && device->cur_fbo == tex->fbo)
		device->cur_fbo = NULL;
}

static bool load_sampler_on_textures(gs_device_t *device, gs_samplerstate_t *ss, int sampler_unit)
{
	struct gs_shader *shader = device->cur_pixel_shader;
	size_t i;

	for (i = 0; i < shader->params.num; i++) {
		struct gs_shader_param *param = shader->params.array + i;

		if (param->type == GS_SHADER_PARAM_TEXTURE && param->sampler_id == (size_t)sampler_unit &&
		    param->texture_id < GS_MAX_TEXTURES) {
			/* What the unit holds, not param->texture: that is what
			 * the shader was last used with, which may be destroyed
			 * by now (#7977). */
			struct gs_texture *tex = device->cur_textures[param->texture_id];
			if (!tex)
				continue;

			GLuint sampler_obj = get_sampler_obj(ss, tex, device->cur_texture_decode[param->texture_id]);
			if (ss && !sampler_obj)
				return false;
			if (!device_bind_sampler_unit(device, (GLuint)param->texture_id, sampler_obj))
				return false;
		}
	}

	return true;
}

void device_load_samplerstate(gs_device_t *device, gs_samplerstate_t *ss, int unit)
{
	if (unit < 0 || unit >= GS_MAX_TEXTURES) {
		blog(LOG_ERROR, "device_load_samplerstate (GL) failed");
		return;
	}

	/* need a pixel shader to properly bind samplers */
	if (!device->cur_pixel_shader)
		ss = NULL;

	if (device->cur_samplers[unit] == ss)
		return;

	device->cur_samplers[unit] = ss;

	if (!device->cur_pixel_shader)
		return;

	if (!load_sampler_on_textures(device, ss, unit))
		blog(LOG_ERROR, "device_load_samplerstate (GL) failed");
}

void device_load_vertexshader(gs_device_t *device, gs_shader_t *vertshader)
{
	if (device->cur_vertex_shader == vertshader)
		return;

	if (vertshader && vertshader->type != GS_SHADER_VERTEX) {
		blog(LOG_ERROR, "Specified shader is not a vertex shader");
		blog(LOG_ERROR, "device_load_vertexshader (GL) failed");
		return;
	}

	device->cur_vertex_shader = vertshader;
}

static void load_default_pixelshader_samplers(struct gs_device *device, struct gs_shader *ps)
{
	size_t i;
	if (!ps)
		return;

	/* gs_pixelshader_create() reports the samplers that have no unit */
	for (i = 0; i < ps->samplers.num && i < GS_MAX_TEXTURES; i++) {
		struct gs_sampler_state *ss = ps->samplers.array[i];
		device->cur_samplers[i] = ss;
	}

	for (; i < GS_MAX_TEXTURES; i++)
		device->cur_samplers[i] = NULL;
}

void device_load_pixelshader(gs_device_t *device, gs_shader_t *pixelshader)
{
	if (device->cur_pixel_shader == pixelshader)
		return;

	if (pixelshader && pixelshader->type != GS_SHADER_PIXEL) {
		blog(LOG_ERROR, "Specified shader is not a pixel shader");
		goto fail;
	}

	device->cur_pixel_shader = pixelshader;

	clear_textures(device);

	if (pixelshader)
		load_default_pixelshader_samplers(device, pixelshader);
	return;

fail:
	blog(LOG_ERROR, "device_load_pixelshader (GL) failed");
}

void device_load_default_samplerstate(gs_device_t *device, bool b_3d, int unit)
{
	/* TODO */
	UNUSED_PARAMETER(device);
	UNUSED_PARAMETER(b_3d);
	UNUSED_PARAMETER(unit);
}

gs_shader_t *device_get_vertex_shader(const gs_device_t *device)
{
	return device->cur_vertex_shader;
}

gs_shader_t *device_get_pixel_shader(const gs_device_t *device)
{
	return device->cur_pixel_shader;
}

gs_texture_t *device_get_render_target(const gs_device_t *device)
{
	return device->cur_render_target;
}

gs_zstencil_t *device_get_zstencil_target(const gs_device_t *device)
{
	return device->cur_zstencil_buffer;
}

static bool get_tex_dimensions(gs_texture_t *tex, uint32_t *width, uint32_t *height)
{
	if (tex->type == GS_TEXTURE_2D) {
		struct gs_texture_2d *tex2d = (struct gs_texture_2d *)tex;
		*width = tex2d->width;
		*height = tex2d->height;
		return true;

	} else if (tex->type == GS_TEXTURE_CUBE) {
		struct gs_texture_cube *cube = (struct gs_texture_cube *)tex;
		*width = cube->size;
		*height = cube->size;
		return true;
	}

	blog(LOG_ERROR, "Texture must be 2D or cubemap");
	return false;
}

/*
 * This automatically manages FBOs so that render targets are always given
 * an FBO that matches their width/height/format to maximize optimization
 */
struct fbo_info *get_fbo(gs_texture_t *tex, uint32_t width, uint32_t height)
{
	if (tex->fbo && tex->fbo->width == width && tex->fbo->height == height && tex->fbo->format == tex->format)
		return tex->fbo;

	GLuint fbo = 0;
	gl_clear_errors();
	glGenFramebuffers(1, &fbo);
	if (!gl_success("glGenFramebuffers")) {
		/* a name it gave all the same is not kept */
		if (fbo) {
			glDeleteFramebuffers(1, &fbo);
			gl_success("glDeleteFramebuffers");
		}
		return NULL;
	}

	/* The one for the last size goes, also while it is the device's. */
	if (tex->fbo) {
		if (tex->device && tex->device->cur_fbo == tex->fbo)
			tex->device->cur_fbo = NULL;
		fbo_info_destroy(tex->fbo);
	}

	tex->fbo = bmalloc(sizeof(struct fbo_info));
	tex->fbo->fbo = fbo;
	tex->fbo->width = width;
	tex->fbo->height = height;
	tex->fbo->format = tex->format;
	tex->fbo->cur_render_target = NULL;
	tex->fbo->cur_render_side = 0;
	tex->fbo->cur_zstencil_buffer = NULL;

	return tex->fbo;
}

static inline struct fbo_info *get_fbo_by_tex(gs_texture_t *tex)
{
	uint32_t width, height;
	if (!get_tex_dimensions(tex, &width, &height))
		return NULL;

	return get_fbo(tex, width, height);
}

static bool set_current_fbo(gs_device_t *device, struct fbo_info *fbo)
{
	if (device->cur_fbo != fbo) {
		GLuint fbo_obj = fbo ? fbo->fbo : 0;
		if (!gl_bind_framebuffer(GL_DRAW_FRAMEBUFFER, fbo_obj))
			return false;

		if (device->cur_fbo) {
			device->cur_fbo->cur_render_target = NULL;
			device->cur_fbo->cur_zstencil_buffer = NULL;
		}
	}

	device->cur_fbo = fbo;
	return true;
}

static bool attach_rendertarget(struct fbo_info *fbo, gs_texture_t *tex, int side)
{
	/* All sides of a cube share its framebuffer (#8040). */
	if (fbo->cur_render_target == tex && fbo->cur_render_side == side)
		return true;

	fbo->cur_render_target = tex;
	fbo->cur_render_side = side;

	if (tex->type == GS_TEXTURE_2D) {
		glFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex->texture, 0);

	} else if (tex->type == GS_TEXTURE_CUBE) {
		glFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0,
				       (GLenum)(GL_TEXTURE_CUBE_MAP_POSITIVE_X + side), tex->texture, 0);

	} else {
		return false;
	}

	return gl_success_hot("glFramebufferTexture2D");
}

static bool attach_zstencil(struct fbo_info *fbo, gs_zstencil_t *zs)
{
	GLuint zsbuffer = 0;
	GLenum zs_attachment = GL_DEPTH_STENCIL_ATTACHMENT;

	/* A framebuffer forgets its depth buffer when the device leaves it,
	 * but GL keeps it attached: without one, take off what may be there
	 * (#8040). */
	if (zs && fbo->cur_zstencil_buffer == zs)
		return true;

	fbo->cur_zstencil_buffer = zs;

	if (zs) {
		zsbuffer = zs->buffer;
		zs_attachment = zs->attachment;
	}

	gl_clear_errors();
	glFramebufferRenderbuffer(GL_DRAW_FRAMEBUFFER, zs_attachment, GL_RENDERBUFFER, zsbuffer);
	if (!gl_success("glFramebufferRenderbuffer"))
		return false;

	return true;
}

static bool set_target(gs_device_t *device, gs_texture_t *tex, int side, gs_zstencil_t *zs, enum gs_color_space space)
{
	device->cur_color_space = space;

	if (device->cur_render_target == tex && device->cur_zstencil_buffer == zs && device->cur_render_side == side)
		return true;

	device->cur_render_target = tex;
	device->cur_render_side = side;
	device->cur_zstencil_buffer = zs;

	if (!tex)
		return set_current_fbo(device, NULL);

	struct fbo_info *const fbo = get_fbo_by_tex(tex);
	if (!fbo)
		return false;

	set_current_fbo(device, fbo);

	if (!attach_rendertarget(fbo, tex, side))
		return false;
	if (!attach_zstencil(fbo, zs))
		return false;

	return true;
}

void device_set_render_target(gs_device_t *device, gs_texture_t *tex, gs_zstencil_t *zstencil)
{
	if (tex) {
		if (tex->type != GS_TEXTURE_2D) {
			blog(LOG_ERROR, "Texture is not a 2D texture");
			goto fail;
		}

		if (!tex->is_render_target) {
			blog(LOG_ERROR, "Texture is not a render target");
			goto fail;
		}
	}

	if (!set_target(device, tex, 0, zstencil, GS_CS_SRGB))
		goto fail;

	return;

fail:
	blog(LOG_ERROR, "device_set_render_target (GL) failed");
}

void device_set_render_target_with_color_space(gs_device_t *device, gs_texture_t *tex, gs_zstencil_t *zstencil,
					       enum gs_color_space space)
{
	if (tex) {
		if (tex->type != GS_TEXTURE_2D) {
			blog(LOG_ERROR, "Texture is not a 2D texture");
			goto fail;
		}

		if (!tex->is_render_target) {
			blog(LOG_ERROR, "Texture is not a render target");
			goto fail;
		}
	}

	if (!set_target(device, tex, 0, zstencil, space))
		goto fail;

	return;

fail:
	blog(LOG_ERROR, "device_set_render_target_with_color_space (GL) failed");
}

void device_set_cube_render_target(gs_device_t *device, gs_texture_t *cubetex, int side, gs_zstencil_t *zstencil)
{
	if (cubetex) {
		if (cubetex->type != GS_TEXTURE_CUBE) {
			blog(LOG_ERROR, "Texture is not a cube texture");
			goto fail;
		}

		if (!cubetex->is_render_target) {
			blog(LOG_ERROR, "Texture is not a render target");
			goto fail;
		}
	}

	if (!set_target(device, cubetex, side, zstencil, GS_CS_SRGB))
		goto fail;

	return;

fail:
	blog(LOG_ERROR, "device_set_cube_render_target (GL) failed");
}

void device_enable_framebuffer_srgb(gs_device_t *device, bool enable)
{
	/* This enable belongs to the device's GL context, not the bound FBO.
	 * It starts disabled and survives release and rebind of that context. */
	if (enable ? gl_enable(GL_FRAMEBUFFER_SRGB) : gl_disable(GL_FRAMEBUFFER_SRGB))
		device->cur_framebuffer_srgb = enable;
}

bool device_framebuffer_srgb_enabled(gs_device_t *device)
{
	return device->cur_framebuffer_srgb;
}

void device_copy_texture_region(gs_device_t *device, gs_texture_t *dst, uint32_t dst_x, uint32_t dst_y,
				gs_texture_t *src, uint32_t src_x, uint32_t src_y, uint32_t src_w, uint32_t src_h)
{
	struct gs_texture_2d *src2d = (struct gs_texture_2d *)src;
	struct gs_texture_2d *dst2d = (struct gs_texture_2d *)dst;

	if (!src) {
		blog(LOG_ERROR, "Source texture is NULL");
		goto fail;
	}

	if (!dst) {
		blog(LOG_ERROR, "Destination texture is NULL");
		goto fail;
	}

	if (dst->type != GS_TEXTURE_2D || src->type != GS_TEXTURE_2D) {
		blog(LOG_ERROR, "Source and destination textures must be 2D "
				"textures");
		goto fail;
	}

	if (gs_generalize_format(dst->format) != gs_generalize_format(src->format)) {
		blog(LOG_ERROR, "Source and destination formats do not match");
		goto fail;
	}

	uint32_t nw = (uint32_t)src_w ? (uint32_t)src_w : (src2d->width - src_x);
	uint32_t nh = (uint32_t)src_h ? (uint32_t)src_h : (src2d->height - src_y);

	if (dst2d->width - dst_x < nw || dst2d->height - dst_y < nh) {
		blog(LOG_ERROR, "Destination texture region is not big "
				"enough to hold the source region");
		goto fail;
	}

	if (!gl_copy_texture(device, dst, dst_x, dst_y, src, src_x, src_y, nw, nh))
		goto fail;

	return;

fail:
	blog(LOG_ERROR, "device_copy_texture (GL) failed");
}

void device_copy_texture(gs_device_t *device, gs_texture_t *dst, gs_texture_t *src)
{
	device_copy_texture_region(device, dst, 0, 0, src, 0, 0, 0, 0);
}

void device_begin_frame(gs_device_t *device)
{
	/* does nothing */
	UNUSED_PARAMETER(device);
}

void device_begin_scene(gs_device_t *device)
{
	clear_textures(device);
}

static inline bool can_render(const gs_device_t *device, uint32_t num_verts)
{
	if (!device->cur_vertex_shader) {
		blog(LOG_ERROR, "No vertex shader specified");
		return false;
	}

	if (!device->cur_pixel_shader) {
		blog(LOG_ERROR, "No pixel shader specified");
		return false;
	}

	if (!device->cur_vertex_buffer && (num_verts == 0)) {
		blog(LOG_ERROR, "No vertex buffer specified");
		return false;
	}

	if (!device->cur_swap && !device->cur_render_target) {
		blog(LOG_ERROR, "No active swap chain or render target");
		return false;
	}

	return true;
}

static void update_viewproj_matrix(struct gs_device *device)
{
	struct gs_shader *vs = device->cur_vertex_shader;
	struct matrix4 cur_proj;

	gs_matrix_get(&device->cur_view);
	matrix4_copy(&cur_proj, &device->cur_proj);

	if (device->cur_fbo) {
		cur_proj.x.y = -cur_proj.x.y;
		cur_proj.y.y = -cur_proj.y.y;
		cur_proj.z.y = -cur_proj.z.y;
		cur_proj.t.y = -cur_proj.t.y;

		glFrontFace(GL_CW);
	} else {
		glFrontFace(GL_CCW);
	}

	gl_success_hot("glFrontFace");

	matrix4_mul(&device->cur_viewproj, &device->cur_view, &cur_proj);
	matrix4_transpose(&device->cur_viewproj, &device->cur_viewproj);

	if (vs->viewproj)
		gs_shader_set_matrix4(vs->viewproj, &device->cur_viewproj);
}

static inline struct gs_program *find_program(const struct gs_device *device)
{
	struct gs_program *program = device->first_program;

	while (program) {
		if (program->vertex_shader == device->cur_vertex_shader &&
		    program->pixel_shader == device->cur_pixel_shader)
			return program;

		program = program->next;
	}

	return NULL;
}

static inline struct gs_program *get_shader_program(struct gs_device *device)
{
	struct gs_program *program = find_program(device);

	if (!program)
		program = gs_program_create(device);

	return program;
}

void device_draw(gs_device_t *device, enum gs_draw_mode draw_mode, uint32_t start_vert, uint32_t num_verts)
{
	struct gs_vertex_buffer *vb = device->cur_vertex_buffer;
	struct gs_index_buffer *ib = device->cur_index_buffer;
	GLenum topology = convert_gs_topology(draw_mode);
	gs_effect_t *effect = gs_get_effect();
	struct gs_program *program;

	if (!can_render(device, num_verts))
		goto fail;

	if (effect)
		gs_effect_update_params(effect);

	program = get_shader_program(device);
	if (!program)
		goto fail;

	if (vb)
		load_vb_buffers(program, vb, ib);
	else
		gl_bind_vertex_array(device->empty_vao);

	if (program != device->cur_program || device->cur_program_obj != program->obj) {
		if (device->cur_program_obj != program->obj) {
			glUseProgram(program->obj);
			if (!gl_success_hot("glUseProgram"))
				goto fail;
			device->cur_program_obj = program->obj;
		}
		device->cur_program = program;
	}

	update_viewproj_matrix(device);

	program_update_params(program);

	if (ib) {
		if (num_verts == 0)
			num_verts = (uint32_t)device->cur_index_buffer->num;
		glDrawElements(topology, (GLsizei)num_verts, ib->gl_type, (const GLvoid *)(start_vert * ib->width));
		if (!gl_success_hot("glDrawElements"))
			goto fail;

	} else {
		if (num_verts == 0)
			num_verts = (uint32_t)device->cur_vertex_buffer->num;
		glDrawArrays(topology, (GLint)start_vert, (GLsizei)num_verts);
		if (!gl_success_hot("glDrawArrays"))
			goto fail;
	}

	return;

fail:
	blog(LOG_ERROR, "device_draw (GL) failed");
}

void device_end_scene(gs_device_t *device)
{
	/* does nothing */
	UNUSED_PARAMETER(device);
}

void device_clear(gs_device_t *device, uint32_t clear_flags, const struct vec4 *color, float depth, uint8_t stencil)
{
	GLbitfield gl_flags = 0;

	if (clear_flags & GS_CLEAR_COLOR) {
		glClearColor(color->x, color->y, color->z, color->w);
		gl_flags |= GL_COLOR_BUFFER_BIT;
	}

	if (clear_flags & GS_CLEAR_DEPTH) {
		glClearDepth(depth);
		gl_flags |= GL_DEPTH_BUFFER_BIT;
	}

	if (clear_flags & GS_CLEAR_STENCIL) {
		glClearStencil(stencil);
		gl_flags |= GL_STENCIL_BUFFER_BIT;
	}

	glClear(gl_flags);
	if (!gl_success_hot("glClear"))
		blog(LOG_ERROR, "device_clear (GL) failed");

	UNUSED_PARAMETER(device);
}

void device_flush(gs_device_t *device)
{
#ifdef __APPLE__
	if (!device->cur_swap)
		glFlush();
#else
	glFlush();

	UNUSED_PARAMETER(device);
#endif
}

void device_set_cull_mode(gs_device_t *device, enum gs_cull_mode mode)
{
	if (device->cur_cull_mode == mode)
		return;

	if (device->cur_cull_mode == GS_NEITHER)
		gl_enable(GL_CULL_FACE);

	device->cur_cull_mode = mode;

	if (mode == GS_BACK)
		gl_cull_face(GL_BACK);
	else if (mode == GS_FRONT)
		gl_cull_face(GL_FRONT);
	else
		gl_disable(GL_CULL_FACE);
}

enum gs_cull_mode device_get_cull_mode(const gs_device_t *device)
{
	return device->cur_cull_mode;
}

void device_enable_blending(gs_device_t *device, bool enable)
{
	if (enable)
		gl_enable(GL_BLEND);
	else
		gl_disable(GL_BLEND);

	UNUSED_PARAMETER(device);
}

void device_enable_depth_test(gs_device_t *device, bool enable)
{
	if (enable)
		gl_enable(GL_DEPTH_TEST);
	else
		gl_disable(GL_DEPTH_TEST);

	UNUSED_PARAMETER(device);
}

void device_enable_stencil_test(gs_device_t *device, bool enable)
{
	if (enable)
		gl_enable(GL_STENCIL_TEST);
	else
		gl_disable(GL_STENCIL_TEST);

	UNUSED_PARAMETER(device);
}

void device_enable_stencil_write(gs_device_t *device, bool enable)
{
	if (enable)
		glStencilMask(0xFFFFFFFF);
	else
		glStencilMask(0);

	UNUSED_PARAMETER(device);
}

void device_enable_color(gs_device_t *device, bool red, bool green, bool blue, bool alpha)
{
	glColorMask(red, green, blue, alpha);

	UNUSED_PARAMETER(device);
}

void device_blend_function(gs_device_t *device, enum gs_blend_type src, enum gs_blend_type dest)
{
	GLenum gl_src = convert_gs_blend_type(src);
	GLenum gl_dst = convert_gs_blend_type(dest);

	glBlendFunc(gl_src, gl_dst);
	if (!gl_success_hot("glBlendFunc"))
		blog(LOG_ERROR, "device_blend_function (GL) failed");

	UNUSED_PARAMETER(device);
}

void device_blend_function_separate(gs_device_t *device, enum gs_blend_type src_c, enum gs_blend_type dest_c,
				    enum gs_blend_type src_a, enum gs_blend_type dest_a)
{
	GLenum gl_src_c = convert_gs_blend_type(src_c);
	GLenum gl_dst_c = convert_gs_blend_type(dest_c);
	GLenum gl_src_a = convert_gs_blend_type(src_a);
	GLenum gl_dst_a = convert_gs_blend_type(dest_a);

	glBlendFuncSeparate(gl_src_c, gl_dst_c, gl_src_a, gl_dst_a);
	if (!gl_success_hot("glBlendFuncSeparate"))
		blog(LOG_ERROR, "device_blend_function_separate (GL) failed");

	UNUSED_PARAMETER(device);
}

void device_blend_op(gs_device_t *device, enum gs_blend_op_type op)
{
	GLenum gl_blend_op = convert_gs_blend_op_type(op);

	glBlendEquation(gl_blend_op);
	if (!gl_success_hot("glBlendEquation"))
		blog(LOG_ERROR, "device_blend_op (GL) failed");

	UNUSED_PARAMETER(device);
}

void device_depth_function(gs_device_t *device, enum gs_depth_test test)
{
	GLenum gl_test = convert_gs_depth_test(test);

	glDepthFunc(gl_test);
	if (!gl_success_hot("glDepthFunc"))
		blog(LOG_ERROR, "device_depth_function (GL) failed");

	UNUSED_PARAMETER(device);
}

void device_stencil_function(gs_device_t *device, enum gs_stencil_side side, enum gs_depth_test test)
{
	GLenum gl_side = convert_gs_stencil_side(side);
	GLenum gl_test = convert_gs_depth_test(test);

	glStencilFuncSeparate(gl_side, gl_test, 0, 0xFFFFFFFF);
	if (!gl_success_hot("glStencilFuncSeparate"))
		blog(LOG_ERROR, "device_stencil_function (GL) failed");

	UNUSED_PARAMETER(device);
}

void device_stencil_op(gs_device_t *device, enum gs_stencil_side side, enum gs_stencil_op_type fail,
		       enum gs_stencil_op_type zfail, enum gs_stencil_op_type zpass)
{
	GLenum gl_side = convert_gs_stencil_side(side);
	GLenum gl_fail = convert_gs_stencil_op(fail);
	GLenum gl_zfail = convert_gs_stencil_op(zfail);
	GLenum gl_zpass = convert_gs_stencil_op(zpass);

	glStencilOpSeparate(gl_side, gl_fail, gl_zfail, gl_zpass);
	if (!gl_success_hot("glStencilOpSeparate"))
		blog(LOG_ERROR, "device_stencil_op (GL) failed");

	UNUSED_PARAMETER(device);
}

static inline uint32_t get_target_height(const struct gs_device *device)
{
	if (!device->cur_render_target)
		return device_get_height(device);

	if (device->cur_render_target->type == GS_TEXTURE_2D)
		return gs_texture_get_height(device->cur_render_target);
	else /* cube map */
		return gs_cubetexture_get_size(device->cur_render_target);
}

void device_set_viewport(gs_device_t *device, int x, int y, int width, int height)
{
	uint32_t base_height = 0;

	/* GL uses bottom-up coordinates for viewports.  We want top-down */
	if (device->cur_render_target) {
		base_height = get_target_height(device);
	} else if (device->cur_swap) {
		uint32_t dw;
		gl_getclientsize(device->cur_swap, &dw, &base_height);
	}

	GLint gl_y = y;
	if (base_height && !device->cur_fbo)
		gl_y = (GLint)base_height - y - height;

	glViewport(x, gl_y, width, height);
	if (!gl_success_hot("glViewport"))
		blog(LOG_ERROR, "device_set_viewport (GL) failed");

	device->cur_viewport.x = x;
	device->cur_viewport.y = y;
	device->cur_viewport.cx = width;
	device->cur_viewport.cy = height;
}

void device_get_viewport(const gs_device_t *device, struct gs_rect *rect)
{
	*rect = device->cur_viewport;
}

void device_set_scissor_rect(gs_device_t *device, const struct gs_rect *rect)
{
	UNUSED_PARAMETER(device);

	if (rect != NULL) {
		glScissor(rect->x, rect->y, rect->cx, rect->cy);
		if (gl_success_hot("glScissor") && gl_enable(GL_SCISSOR_TEST))
			return;

	} else if (gl_disable(GL_SCISSOR_TEST)) {
		return;
	}

	blog(LOG_ERROR, "device_set_scissor_rect (GL) failed");
}

void device_ortho(gs_device_t *device, float left, float right, float top, float bottom, float near, float far)
{
	struct matrix4 *dst = &device->cur_proj;

	float rml = right - left;
	float bmt = bottom - top;
	float fmn = far - near;

	vec4_zero(&dst->x);
	vec4_zero(&dst->y);
	vec4_zero(&dst->z);
	vec4_zero(&dst->t);

	dst->x.x = 2.0f / rml;
	dst->t.x = (left + right) / -rml;

	dst->y.y = 2.0f / -bmt;
	dst->t.y = (bottom + top) / bmt;

	dst->z.z = -2.0f / fmn;
	dst->t.z = (far + near) / -fmn;

	dst->t.w = 1.0f;
}

void device_frustum(gs_device_t *device, float left, float right, float top, float bottom, float near, float far)
{
	struct matrix4 *dst = &device->cur_proj;

	float rml = right - left;
	float tmb = top - bottom;
	float nmf = near - far;
	float nearx2 = 2.0f * near;

	vec4_zero(&dst->x);
	vec4_zero(&dst->y);
	vec4_zero(&dst->z);
	vec4_zero(&dst->t);

	dst->x.x = nearx2 / rml;
	dst->z.x = (left + right) / rml;

	dst->y.y = nearx2 / tmb;
	dst->z.y = (bottom + top) / tmb;

	dst->z.z = (far + near) / nmf;
	dst->t.z = 2.0f * (near * far) / nmf;

	dst->z.w = -1.0f;
}

void device_projection_push(gs_device_t *device)
{
	da_push_back(device->proj_stack, &device->cur_proj);
}

void device_projection_pop(gs_device_t *device)
{
	struct matrix4 *end;
	if (!device->proj_stack.num)
		return;

	end = da_end(device->proj_stack);
	device->cur_proj = *end;
	da_pop_back(device->proj_stack);
}

void device_debug_marker_begin(gs_device_t *device, const char *markername, const float color[4])
{
	UNUSED_PARAMETER(device);
	UNUSED_PARAMETER(color);

	glPushDebugGroupKHR(GL_DEBUG_SOURCE_APPLICATION, 0, -1, markername);
}

void device_debug_marker_end(gs_device_t *device)
{
	UNUSED_PARAMETER(device);

	glPopDebugGroupKHR();
}

void gs_swapchain_destroy(gs_swapchain_t *swapchain)
{
	if (!swapchain)
		return;

	if (swapchain->device->cur_swap == swapchain)
		device_load_swapchain(swapchain->device, NULL);

	gl_platform_cleanup_swapchain(swapchain);

	gl_windowinfo_destroy(swapchain->wi);
	bfree(swapchain);
}

bool device_nv12_available(gs_device_t *device)
{
	UNUSED_PARAMETER(device);
#ifdef _WIN32
	return false;
#else
	return true; // always a split R8,R8G8 texture.
#endif
}

uint32_t device_get_max_texture_size(gs_device_t *device)
{
	return device->max_texture_size;
}

bool device_p010_available(gs_device_t *device)
{
	UNUSED_PARAMETER(device);
#ifdef _WIN32
	return false;
#else
	return true; // always a split R16,R16G16 texture.
#endif
}

uint32_t gs_voltexture_get_width(const gs_texture_t *voltex)
{
	/* TODO */
	UNUSED_PARAMETER(voltex);
	return 0;
}

uint32_t gs_voltexture_get_height(const gs_texture_t *voltex)
{
	/* TODO */
	UNUSED_PARAMETER(voltex);
	return 0;
}

uint32_t gs_voltexture_get_depth(const gs_texture_t *voltex)
{
	/* TODO */
	UNUSED_PARAMETER(voltex);
	return 0;
}

enum gs_color_format gs_voltexture_get_color_format(const gs_texture_t *voltex)
{
	/* TODO */
	UNUSED_PARAMETER(voltex);
	return GS_UNKNOWN;
}

static inline bool samplerstate_owns_obj(const struct gs_sampler_state *ss, GLuint obj)
{
	if (!obj)
		return false;

	for (int r = 0; r < 2; r++) {
		for (int s = 0; s < 2; s++) {
			if (ss->objs[r][s] == obj)
				return true;
		}
	}
	return false;
}

void gs_samplerstate_destroy(gs_samplerstate_t *samplerstate)
{
	if (!samplerstate)
		return;

	if (samplerstate->device) {
		gs_device_t *device = samplerstate->device;
		for (GLuint i = 0; i < GS_MAX_TEXTURES; i++) {
			if (device->cur_samplers[i] == samplerstate)
				device->cur_samplers[i] = NULL;
			if (samplerstate_owns_obj(samplerstate, device->cur_bound_samplers[i])) {
				gl_bind_sampler(i, 0);
				device->cur_bound_samplers[i] = 0;
			}
		}

		/* A sampler set for a shader's next draw waits in its parameter,
		 * also while another shader is loaded (#8037). */
		for (struct gs_shader *shader = device->first_shader; shader; shader = shader->next) {
			for (size_t i = 0; i < shader->params.num; i++) {
				if (shader->params.array[i].next_sampler == samplerstate)
					shader->params.array[i].next_sampler = NULL;
			}
		}
	}

	samplerstate_release(samplerstate);
}

/* Ends the running segment of the range's chain, if any, and starts the
 * next. On a GL error the chain stops and the run's timers give no data. */
static void timer_chain_next(struct gs_timer_range *range)
{
	if (range->segments)
		glEndQuery(GL_TIME_ELAPSED);

	if (range->segments == range->queries.num) {
		GLuint query = 0;
		gl_clear_errors();
		glGenQueries(1, &query);
		if (!gl_success("glGenQueries")) {
			range->device->cur_timer_range = NULL;
			range->run = 0;
			return;
		}
		da_push_back(range->queries, &query);
	}

	glBeginQuery(GL_TIME_ELAPSED, range->queries.array[range->segments]);
	if (!gl_success_hot("glBeginQuery")) {
		range->device->cur_timer_range = NULL;
		range->run = 0;
		return;
	}
	range->segments++;
}

void gs_timer_destroy(gs_timer_t *timer)
{
	if (!timer)
		return;

	if (!timer->device->timer_chain) {
		glDeleteQueries(2, timer->queries);
		gl_success("glDeleteQueries");
	}

	bfree(timer);
}

void gs_timer_begin(gs_timer_t *timer)
{
	if (timer->device->timer_chain) {
		struct gs_timer_range *range = timer->device->cur_timer_range;
		timer->run = 0;
		timer->end = SIZE_MAX;
		if (!range)
			return;
		timer_chain_next(range);
		if (!range->run)
			return;
		timer->run = range->run;
		timer->begin = range->segments - 1;
		return;
	}

	glQueryCounter(timer->queries[0], GL_TIMESTAMP);
	gl_success_hot("glQueryCounter");
}

void gs_timer_end(gs_timer_t *timer)
{
	if (timer->device->timer_chain) {
		struct gs_timer_range *range = timer->device->cur_timer_range;
		if (!range || !timer->run || range->run != timer->run) {
			timer->run = 0;
			return;
		}
		timer_chain_next(range);
		if (range->run != timer->run) {
			timer->run = 0;
			return;
		}
		timer->end = range->segments - 1;
		return;
	}

	glQueryCounter(timer->queries[1], GL_TIMESTAMP);
	gl_success_hot("glQueryCounter");
}

static int gl_timer_query_available(unsigned int query, void *ctx)
{
	(void)ctx;
	GLint available = 0;
	glGetQueryObjectiv(query, GL_QUERY_RESULT_AVAILABLE, &available);
	gl_success("glGetQueryObjectiv");
	return available != GL_FALSE;
}

static uint64_t gl_timer_query_result(unsigned int query, void *ctx)
{
	(void)ctx;
	GLuint64 value = 0;
	glGetQueryObjectui64v(query, GL_QUERY_RESULT, &value);
	gl_success("glGetQueryObjectui64v");
	return (uint64_t)value;
}

bool gs_timer_get_data(gs_timer_t *timer, uint64_t *ticks)
{
	if (timer->device->timer_chain) {
		if (!timer->run || timer->end == SIZE_MAX || timer->end < timer->begin)
			return false;
		struct gs_device *device = timer->device;
		for (size_t i = 0; i < device->timer_ranges.num; i++) {
			struct gs_timer_range *range = device->timer_ranges.array[i];
			if (range->run != timer->run || !range->resolved || timer->end >= range->sums.num)
				continue;
			*ticks = range->sums.array[timer->end] - range->sums.array[timer->begin];
			return true;
		}
		return false;
	}

	return obs_gl_timer_read_nonblocking(timer->queries[0], timer->queries[1], gl_timer_query_available,
					     gl_timer_query_result, NULL, ticks);
}

void gs_timer_range_destroy(gs_timer_range_t *range)
{
	if (!range)
		return;

	struct gs_device *device = range->device;
	if (device->cur_timer_range == range) {
		glEndQuery(GL_TIME_ELAPSED);
		gl_success_hot("glEndQuery");
		device->cur_timer_range = NULL;
	}
	if (range->queries.num) {
		glDeleteQueries((GLsizei)range->queries.num, range->queries.array);
		gl_success("glDeleteQueries");
	}
	da_erase_item(device->timer_ranges, &range);
	da_free(range->queries);
	da_free(range->sums);
	bfree(range);
}

void gs_timer_range_begin(gs_timer_range_t *range)
{
	struct gs_device *device = range->device;
	if (!device->timer_chain)
		return;

	if (device->cur_timer_range)
		gs_timer_range_end(device->cur_timer_range);

	range->segments = 0;
	range->resolved = false;
	range->run = ++device->timer_run;
	device->cur_timer_range = range;
	timer_chain_next(range);
}

void gs_timer_range_end(gs_timer_range_t *range)
{
	struct gs_device *device = range->device;
	if (!device->timer_chain || device->cur_timer_range != range)
		return;

	glEndQuery(GL_TIME_ELAPSED);
	gl_success_hot("glEndQuery");
	device->cur_timer_range = NULL;
}

bool gs_timer_range_get_data(gs_timer_range_t *range, bool *disjoint, uint64_t *frequency)
{
	*disjoint = false;
	*frequency = 1000000000;

	struct gs_device *device = range->device;
	if (!device->timer_chain)
		return true;

	/* A chain that still runs or stopped on an error has no data */
	if (device->cur_timer_range == range || !range->run) {
		*disjoint = true;
		return true;
	}

	if (!range->resolved) {
		da_resize(range->sums, range->segments + 1);
		range->sums.array[0] = 0;
		for (size_t i = 0; i < range->segments; i++) {
			GLuint64 ns = 0;
			glGetQueryObjectui64v(range->queries.array[i], GL_QUERY_RESULT, &ns);
			if (!gl_success("glGetQueryObjectui64v")) {
				*disjoint = true;
				return true;
			}
			range->sums.array[i + 1] = range->sums.array[i] + ns;
		}
		range->resolved = true;
	}
	return true;
}
