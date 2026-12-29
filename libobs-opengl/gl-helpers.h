/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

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

#pragma once

static const char *gl_error_to_str(GLenum errorcode)
{
	static const struct {
		GLenum error;
		const char *str;
	} err_to_str[] = {
		{
			GL_INVALID_ENUM,
			"GL_INVALID_ENUM",
		},
		{
			GL_INVALID_VALUE,
			"GL_INVALID_VALUE",
		},
		{
			GL_INVALID_OPERATION,
			"GL_INVALID_OPERATION",
		},
		{
			GL_INVALID_FRAMEBUFFER_OPERATION,
			"GL_INVALID_FRAMEBUFFER_OPERATION",
		},
		{
			GL_OUT_OF_MEMORY,
			"GL_OUT_OF_MEMORY",
		},
		{
			GL_STACK_UNDERFLOW,
			"GL_STACK_UNDERFLOW",
		},
		{
			GL_STACK_OVERFLOW,
			"GL_STACK_OVERFLOW",
		},
	};
	for (size_t i = 0; i < sizeof(err_to_str) / sizeof(*err_to_str); i++) {
		if (err_to_str[i].error == errorcode)
			return err_to_str[i].str;
	}
	return "Unknown";
}

/*
 * Okay, so GL error handling is..  unclean to work with.  I don't want
 * to have to keep typing out the same stuff over and over again do I'll just
 * make a bunch of helper functions to make it a bit easier to handle errors
 */

static inline bool gl_success(const char *funcname)
{
	GLenum errorcode = glGetError();
	if (errorcode != GL_NO_ERROR) {
		int attempts = 8;
		do {
			blog(LOG_ERROR, "%s failed, glGetError returned %s(0x%X)", funcname, gl_error_to_str(errorcode),
			     errorcode);
			errorcode = glGetError();

			--attempts;
			if (attempts == 0) {
				blog(LOG_ERROR, "Too many GL errors, moving on");
				break;
			}
		} while (errorcode != GL_NO_ERROR);
		return false;
	}

	return true;
}

/* Release builds leave errors from gl_success_hot() calls queued. Drain them
 * before a checked creation/allocation call, so gl_success() only reports
 * errors raised by its own call (#6561). Debug builds check every call, so
 * nothing is stale there. */
static inline void gl_clear_errors(void)
{
#if !defined(_DEBUG) && !defined(OBS_GL_CHECK_ERRORS)
	int attempts = 8;
	GLenum errorcode;
	while (attempts-- > 0 && (errorcode = glGetError()) != GL_NO_ERROR)
		blog(LOG_DEBUG, "stale GL error from an earlier call: %s(0x%X)", gl_error_to_str(errorcode), errorcode);
#endif
}

/* Per-draw/per-frame state calls use gl_success_hot(). glGetError() forces a
 * synchronous flush under Mesa glthread and NVIDIA threaded optimization, so
 * release builds skip it there (#6561). Creation and allocation paths keep
 * gl_success() so their failures stay detected. Define OBS_GL_CHECK_ERRORS
 * to check hot paths in release builds too. */
static inline bool gl_success_hot(const char *funcname)
{
#if !defined(_DEBUG) && !defined(OBS_GL_CHECK_ERRORS)
	(void)funcname;
	return true;
#else
	return gl_success(funcname);
#endif
}

static inline bool gl_gen_textures(GLsizei num_texture, GLuint *textures)
{
	gl_clear_errors();
	glGenTextures(num_texture, textures);
	return gl_success("glGenTextures");
}

static inline bool gl_bind_texture(GLenum target, GLuint texture)
{
	glBindTexture(target, texture);
	return gl_success_hot("glBindTexture");
}

static inline void gl_delete_textures(GLsizei num_buffers, GLuint *buffers)
{
	glDeleteTextures(num_buffers, buffers);
	gl_success("glDeleteTextures");
}

static inline bool gl_gen_samplers(GLsizei num_samplers, GLuint *samplers)
{
	gl_clear_errors();
	glGenSamplers(num_samplers, samplers);
	return gl_success("glGenSamplers");
}

static inline bool gl_bind_sampler(GLuint unit, GLuint sampler)
{
	glBindSampler(unit, sampler);
	return gl_success_hot("glBindSampler");
}

static inline void gl_delete_samplers(GLsizei num_samplers, GLuint *samplers)
{
	glDeleteSamplers(num_samplers, samplers);
	gl_success("glDeleteSamplers");
}

static inline bool gl_gen_buffers(GLsizei num_buffers, GLuint *buffers)
{
	gl_clear_errors();
	glGenBuffers(num_buffers, buffers);
	return gl_success("glGenBuffers");
}

static inline bool gl_bind_buffer(GLenum target, GLuint buffer)
{
	glBindBuffer(target, buffer);
	return gl_success_hot("glBindBuffer");
}

static inline void gl_delete_buffers(GLsizei num_buffers, GLuint *buffers)
{
	glDeleteBuffers(num_buffers, buffers);
	gl_success("glDeleteBuffers");
}

static inline bool gl_gen_vertex_arrays(GLsizei num_arrays, GLuint *arrays)
{
	gl_clear_errors();
	glGenVertexArrays(num_arrays, arrays);
	return gl_success("glGenVertexArrays");
}

static inline bool gl_bind_vertex_array(GLuint array)
{
	glBindVertexArray(array);
	return gl_success_hot("glBindVertexArray");
}

static inline void gl_delete_vertex_arrays(GLsizei num_arrays, GLuint *arrays)
{
	glDeleteVertexArrays(num_arrays, arrays);
	gl_success("glDeleteVertexArrays");
}

static inline bool gl_bind_renderbuffer(GLenum target, GLuint buffer)
{
	glBindRenderbuffer(target, buffer);
	return gl_success_hot("glBindRendebuffer");
}

static inline bool gl_gen_framebuffers(GLsizei num_arrays, GLuint *arrays)
{
	gl_clear_errors();
	glGenFramebuffers(num_arrays, arrays);
	return gl_success("glGenFramebuffers");
}

static inline bool gl_bind_framebuffer(GLenum target, GLuint buffer)
{
	glBindFramebuffer(target, buffer);
	return gl_success_hot("glBindFramebuffer");
}

static inline void gl_delete_framebuffers(GLsizei num_arrays, GLuint *arrays)
{
	glDeleteFramebuffers(num_arrays, arrays);
	gl_success("glDeleteFramebuffers");
}

static inline bool gl_tex_param_f(GLenum target, GLenum param, GLfloat val)
{
	glTexParameterf(target, param, val);
	return gl_success_hot("glTexParameterf");
}

static inline bool gl_tex_param_fv(GLenum target, GLenum param, GLfloat *val)
{
	glTexParameterfv(target, param, val);
	return gl_success_hot("glTexParameterf");
}

static inline bool gl_tex_param_i(GLenum target, GLenum param, GLint val)
{
	glTexParameteri(target, param, val);
	return gl_success_hot("glTexParameteri");
}

static inline bool gl_active_texture(GLenum texture_id)
{
	glActiveTexture(texture_id);
	return gl_success_hot("glActiveTexture");
}

static inline bool gl_enable(GLenum capability)
{
	glEnable(capability);
	return gl_success_hot("glEnable");
}

static inline bool gl_disable(GLenum capability)
{
	glDisable(capability);
	return gl_success_hot("glDisable");
}

static inline bool gl_cull_face(GLenum faces)
{
	glCullFace(faces);
	return gl_success_hot("glCullFace");
}

static inline bool gl_get_integer_v(GLenum pname, GLint *params)
{
	glGetIntegerv(pname, params);
	return gl_success("glGetIntegerv");
}

/* A block-compressed image (GS_DXT1, GS_DXT3, GS_DXT5) is stored as rows of
 * 4x4 blocks, a partial block at the right and bottom edges included. A
 * block holds 16 pixels of bpp bits: 8 bytes for DXT1, 16 for DXT3/DXT5. */
static inline uint32_t gl_compressed_pitch(enum gs_color_format format, uint32_t width)
{
	return (width + 3) / 4 * gs_get_format_bpp(format) * 2;
}

static inline uint32_t gl_compressed_size(enum gs_color_format format, uint32_t width, uint32_t height)
{
	return gl_compressed_pitch(format, width) * ((height + 3) / 4);
}

/* Whether the rows of an image in the caller's memory follow each other
 * without padding, as the ones for gs_texture_create() do. GL's default is a
 * multiple of 4 bytes, which the buffers of gs_texture_map() have (#8314). */
static inline void gl_unpack_tight_rows(bool tight)
{
	glPixelStorei(GL_UNPACK_ALIGNMENT, tight ? 1 : 4);
}

extern bool gl_init_face(GLenum target, GLenum type, uint32_t num_levels, GLenum format, GLint internal_format,
			 bool compressed, uint32_t width, uint32_t height, uint32_t size, const uint8_t ***p_data);

extern bool gl_copy_texture(struct gs_device *device, struct gs_texture *dst, uint32_t dst_x, uint32_t dst_y,
			    struct gs_texture *src, uint32_t src_x, uint32_t src_y, uint32_t width, uint32_t height);

extern bool gl_create_buffer(GLenum target, GLuint *buffer, GLsizeiptr size, const GLvoid *data, GLenum usage);

extern bool update_buffer(GLenum target, GLuint buffer, const void *data, size_t size);
