/* #6561 item 3: libobs-opengl VAO binding & attribute-layout cache plus
 * thread-safe GL context ownership / handoff verification.
 *
 * Part 1 (white-box counting GL driver, runs everywhere including headless
 * ASan/UBSan/LSan builds):
 *   Compiles libobs-opengl/gl-vertexbuffer.c.h and gl-indexbuffer.c.h against
 *   counting GLAD function pointers (with renamed symbols so libobs.so is
 *   never shadowed) and verifies:
 *   - Repeated draws with the same (vb, program, ib) shadow glBindVertexArray,
 *     glVertexAttribPointer, glEnableVertexAttribArray, glBindBuffer(ARRAY),
 *     and glBindBuffer(ELEMENT_ARRAY) down to 1 setup.
 *   - Switching to a second program with the same attribute locations reuses
 *     the configured VAO with 0 redundant attribute setup calls.
 *   - Switching to a program with swapped/different attribute locations
 *     reconfigures the VAO cleanly and caches the new layout.
 *   - Missing required attribute still returns false without poisoning cache.
 *   - gs_vertexbuffer_flush keeps VAO valid; gs_vertexbuffer_destroy clears
 *     shadowed cur_vao so recycled GLuint VAO IDs still bind cleanly.
 *   - GL_ELEMENT_ARRAY_BUFFER VAO state: switching IBs, flushing an IB while
 *     a VAO is bound (update_buffer unbinds ELEMENT_ARRAY_BUFFER to 0),
 *     creating a new IB while a VAO is bound, and destroying/recycling an IB
 *     all force rebind cleanly.
 *
 * Part 2 (real Mesa OpenGL 4.6 rendering & cross-thread context handoff via
 * libobs-opengl.so, runs whenever DISPLAY or WAYLAND_DISPLAY is set, e.g.
 * under xvfb-run in Linux Tier 2 OFF & ON):
 *   - Indexed and non-indexed draws with exact RGBA stage-surface readback.
 *   - Multiple effects with different/swapped attribute layouts on one VB.
 *   - Dynamic gs_vertexbuffer_flush / gs_vertexbuffer_flush_direct readback.
 *   - Dynamic gs_indexbuffer_flush and mid-stream IB creation while VB bound.
 *   - Bound VB & IB destroy + recreate readback.
 *   - Multi-thread gs_enter_context / gs_leave_context handoff across main
 *     and worker threads with zero EGL_BAD_ACCESS and exact readback. */

#define _POSIX_C_SOURCE 200809L

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>
#include <graphics/graphics.h>
#include <graphics/vec2.h>
#include <graphics/vec3.h>
#include <graphics/vec4.h>
#include <util/bmem.h>
#include <util/threading.h>

/* ============================================================================
 * Part 1: White-box counting GL driver for gl-vertexbuffer.c.h &
 * gl-indexbuffer.c.h (isolated via symbol renaming so libobs.so is untouched)
 * ============================================================================ */

#include "libobs-opengl/build/opengl.pch.h"

struct wb_attrib_binding {
	GLuint buffer;
	GLint size;
	GLenum type;
	GLboolean normalized;
	bool enabled;
};

struct wb_vao_state {
	bool alive;
	GLuint elem_buffer;
	struct wb_attrib_binding attribs[32];
};

#define WB_MAX_VAOS 32
#define WB_MAX_BUFS 64

static struct wb_vao_state wb_vaos[WB_MAX_VAOS];
static GLuint wb_next_vao_id = 1;
static GLuint wb_forced_next_vao_id = 0;
static GLuint wb_next_buf_id = 1;
static GLuint wb_forced_next_buf_id = 0;
static GLuint wb_bound_vao = 0;
static GLuint wb_bound_array_buf = 0;
static uint8_t wb_map_scratch[4096];

static uint64_t wb_bind_vao_calls = 0;
static uint64_t wb_attrib_ptr_calls = 0;
static uint64_t wb_enable_attrib_calls = 0;
static uint64_t wb_bind_array_buf_calls = 0;
static uint64_t wb_bind_elem_buf_calls = 0;
static uint64_t wb_bind_elem_buf_nonzero_calls = 0;
static uint64_t wb_gen_vao_calls = 0;
static uint64_t wb_delete_vao_calls = 0;

static void wb_reset_state(void)
{
	memset(wb_vaos, 0, sizeof(wb_vaos));
	wb_next_vao_id = 1;
	wb_forced_next_vao_id = 0;
	wb_next_buf_id = 1;
	wb_forced_next_buf_id = 0;
	wb_bound_vao = 0;
	wb_bound_array_buf = 0;
	wb_bind_vao_calls = 0;
	wb_attrib_ptr_calls = 0;
	wb_enable_attrib_calls = 0;
	wb_bind_array_buf_calls = 0;
	wb_bind_elem_buf_calls = 0;
	wb_bind_elem_buf_nonzero_calls = 0;
	wb_gen_vao_calls = 0;
	wb_delete_vao_calls = 0;
}

static void wb_reset_counters(void)
{
	wb_bind_vao_calls = 0;
	wb_attrib_ptr_calls = 0;
	wb_enable_attrib_calls = 0;
	wb_bind_array_buf_calls = 0;
	wb_bind_elem_buf_calls = 0;
	wb_bind_elem_buf_nonzero_calls = 0;
}

static GLenum APIENTRY mock_glGetError(void)
{
	return GL_NO_ERROR;
}

static void APIENTRY mock_glGenVertexArrays(GLsizei n, GLuint *arrays)
{
	for (GLsizei i = 0; i < n; i++) {
		wb_gen_vao_calls++;
		GLuint id;
		if (wb_forced_next_vao_id) {
			id = wb_forced_next_vao_id;
			wb_forced_next_vao_id = 0;
		} else {
			id = wb_next_vao_id++;
		}
		assert_true(id > 0 && id < WB_MAX_VAOS);
		memset(&wb_vaos[id], 0, sizeof(wb_vaos[id]));
		wb_vaos[id].alive = true;
		arrays[i] = id;
	}
}

static void APIENTRY mock_glBindVertexArray(GLuint array)
{
	wb_bind_vao_calls++;
	wb_bound_vao = array;
}

static void APIENTRY mock_glDeleteVertexArrays(GLsizei n, const GLuint *arrays)
{
	for (GLsizei i = 0; i < n; i++) {
		wb_delete_vao_calls++;
		GLuint id = arrays[i];
		if (id > 0 && id < WB_MAX_VAOS)
			wb_vaos[id].alive = false;
		if (wb_bound_vao == id)
			wb_bound_vao = 0;
	}
}

static void APIENTRY mock_glGenBuffers(GLsizei n, GLuint *buffers)
{
	for (GLsizei i = 0; i < n; i++) {
		if (wb_forced_next_buf_id) {
			buffers[i] = wb_forced_next_buf_id;
			wb_forced_next_buf_id = 0;
		} else {
			buffers[i] = wb_next_buf_id++;
		}
		assert_true(buffers[i] > 0 && buffers[i] < WB_MAX_BUFS);
	}
}

static void APIENTRY mock_glDeleteBuffers(GLsizei n, const GLuint *buffers)
{
	for (GLsizei i = 0; i < n; i++) {
		GLuint id = buffers[i];
		if (wb_bound_array_buf == id)
			wb_bound_array_buf = 0;
		if (wb_bound_vao > 0 && wb_bound_vao < WB_MAX_VAOS && wb_vaos[wb_bound_vao].elem_buffer == id)
			wb_vaos[wb_bound_vao].elem_buffer = 0;
	}
}

static void APIENTRY mock_glBindBuffer(GLenum target, GLuint buffer)
{
	if (target == GL_ARRAY_BUFFER) {
		wb_bind_array_buf_calls++;
		wb_bound_array_buf = buffer;
	} else if (target == GL_ELEMENT_ARRAY_BUFFER) {
		wb_bind_elem_buf_calls++;
		if (buffer != 0)
			wb_bind_elem_buf_nonzero_calls++;
		if (wb_bound_vao > 0 && wb_bound_vao < WB_MAX_VAOS)
			wb_vaos[wb_bound_vao].elem_buffer = buffer;
	}
}

static void APIENTRY mock_glBufferData(GLenum target, GLsizeiptr size, const void *data, GLenum usage)
{
	(void)target;
	(void)size;
	(void)data;
	(void)usage;
}

static void *APIENTRY mock_glMapBufferRange(GLenum target, GLintptr offset, GLsizeiptr length, GLbitfield access)
{
	(void)target;
	(void)offset;
	(void)access;
	assert_true(length >= 0 && (size_t)length <= sizeof(wb_map_scratch));
	return wb_map_scratch;
}

static GLboolean APIENTRY mock_glUnmapBuffer(GLenum target)
{
	(void)target;
	return GL_TRUE;
}

static void APIENTRY mock_glVertexAttribPointer(GLuint index, GLint size, GLenum type, GLboolean normalized,
						GLsizei stride, const void *pointer)
{
	(void)stride;
	(void)pointer;
	wb_attrib_ptr_calls++;
	assert_true(wb_bound_vao > 0 && wb_bound_vao < WB_MAX_VAOS);
	assert_true(index < 32);
	wb_vaos[wb_bound_vao].attribs[index].buffer = wb_bound_array_buf;
	wb_vaos[wb_bound_vao].attribs[index].size = size;
	wb_vaos[wb_bound_vao].attribs[index].type = type;
	wb_vaos[wb_bound_vao].attribs[index].normalized = normalized;
}

static void APIENTRY mock_glEnableVertexAttribArray(GLuint index)
{
	wb_enable_attrib_calls++;
	assert_true(wb_bound_vao > 0 && wb_bound_vao < WB_MAX_VAOS);
	assert_true(index < 32);
	wb_vaos[wb_bound_vao].attribs[index].enabled = true;
}

/* Provide the GLAD pointers referenced by gl-vertexbuffer.c.h and
 * gl-indexbuffer.c.h (libobs-opengl.so hides its own GLAD symbols, so these
 * stay completely isolated inside the test executable). */
PFNGLGETERRORPROC glad_glGetError = mock_glGetError;
PFNGLGENVERTEXARRAYSPROC glad_glGenVertexArrays = mock_glGenVertexArrays;
PFNGLBINDVERTEXARRAYPROC glad_glBindVertexArray = mock_glBindVertexArray;
PFNGLDELETEVERTEXARRAYSPROC glad_glDeleteVertexArrays = mock_glDeleteVertexArrays;
PFNGLGENBUFFERSPROC glad_glGenBuffers = mock_glGenBuffers;
PFNGLDELETEBUFFERSPROC glad_glDeleteBuffers = mock_glDeleteBuffers;
PFNGLBINDBUFFERPROC glad_glBindBuffer = mock_glBindBuffer;
PFNGLBUFFERDATAPROC glad_glBufferData = mock_glBufferData;
PFNGLMAPBUFFERRANGEPROC glad_glMapBufferRange = mock_glMapBufferRange;
PFNGLUNMAPBUFFERPROC glad_glUnmapBuffer = mock_glUnmapBuffer;
PFNGLVERTEXATTRIBPOINTERPROC glad_glVertexAttribPointer = mock_glVertexAttribPointer;
PFNGLENABLEVERTEXATTRIBARRAYPROC glad_glEnableVertexAttribArray = mock_glEnableVertexAttribArray;

/* Exact equivalents of gl_create_buffer / update_buffer from gl-helpers.c.h
 * so GL_ELEMENT_ARRAY_BUFFER and GL_ARRAY_BUFFER binding side effects match. */
bool gl_create_buffer(GLenum target, GLuint *buffer, GLsizeiptr size, const GLvoid *data, GLenum usage)
{
	bool success;
	if (!gl_gen_buffers(1, buffer))
		return false;
	if (!gl_bind_buffer(target, *buffer))
		return false;

	gl_clear_errors();
	glBufferData(target, size, data, usage);
	success = gl_success("glBufferData");

	gl_bind_buffer(target, 0);
	return success;
}

bool update_buffer(GLenum target, GLuint buffer, const void *data, size_t size)
{
	void *ptr;
	bool success = true;

	if (!gl_bind_buffer(target, buffer))
		return false;

	gl_clear_errors();
	ptr = glMapBufferRange(target, 0, (GLsizeiptr)size, GL_MAP_WRITE_BIT | GL_MAP_INVALIDATE_BUFFER_BIT);
	success = gl_success("glMapBufferRange");
	if (success && ptr) {
		memcpy(ptr, data, size);
		glUnmapBuffer(target);
	}

	gl_bind_buffer(target, 0);
	return success;
}

/* Forward declarations for self-calls inside gl-vertexbuffer.c.h /
 * gl-indexbuffer.c.h after symbol renaming. */
void wb_gs_vertexbuffer_destroy(gs_vertbuffer_t *vb);
void wb_gs_indexbuffer_destroy(gs_indexbuffer_t *ib);

/* Rename exported entry points before including the real implementation files
 * so they never shadow libobs.so in Part 2. */
#define device_vertexbuffer_create wb_device_vertexbuffer_create
#define gs_vertexbuffer_destroy wb_gs_vertexbuffer_destroy
#define gs_vertexbuffer_flush wb_gs_vertexbuffer_flush
#define gs_vertexbuffer_flush_direct wb_gs_vertexbuffer_flush_direct
#define gs_vertexbuffer_get_data wb_gs_vertexbuffer_get_data
#define load_vb_buffers wb_load_vb_buffers
#define device_load_vertexbuffer wb_device_load_vertexbuffer
#define device_indexbuffer_create wb_device_indexbuffer_create
#define gs_indexbuffer_destroy wb_gs_indexbuffer_destroy
#define gs_indexbuffer_flush wb_gs_indexbuffer_flush
#define gs_indexbuffer_flush_direct wb_gs_indexbuffer_flush_direct
#define gs_indexbuffer_get_data wb_gs_indexbuffer_get_data
#define gs_indexbuffer_get_num_indices wb_gs_indexbuffer_get_num_indices
#define gs_indexbuffer_get_type wb_gs_indexbuffer_get_type
#define device_load_indexbuffer wb_device_load_indexbuffer

#include "libobs-opengl/gl-vertexbuffer.c.h"
#include "libobs-opengl/gl-indexbuffer.c.h"

#undef device_vertexbuffer_create
#undef gs_vertexbuffer_destroy
#undef gs_vertexbuffer_flush
#undef gs_vertexbuffer_flush_direct
#undef gs_vertexbuffer_get_data
#undef load_vb_buffers
#undef device_load_vertexbuffer
#undef device_indexbuffer_create
#undef gs_indexbuffer_destroy
#undef gs_indexbuffer_flush
#undef gs_indexbuffer_flush_direct
#undef gs_indexbuffer_get_data
#undef gs_indexbuffer_get_num_indices
#undef gs_indexbuffer_get_type
#undef device_load_indexbuffer

static struct gs_vb_data *wb_make_vb_data(size_t num_verts, bool with_color, bool with_uv)
{
	struct gs_vb_data *data = gs_vbdata_create();
	data->num = num_verts;
	data->points = bzalloc(sizeof(struct vec3) * num_verts);
	if (with_color)
		data->colors = bzalloc(sizeof(uint32_t) * num_verts);
	if (with_uv) {
		data->num_tex = 1;
		data->tvarray = bzalloc(sizeof(struct gs_tvertarray));
		data->tvarray[0].width = 2;
		data->tvarray[0].array = bzalloc(sizeof(struct vec2) * num_verts);
	}
	return data;
}

static void wb_init_program(struct gs_program *prog, struct gs_shader *vs, gs_device_t *dev,
			    const struct shader_attrib *attribs, const GLint *locs, size_t count)
{
	memset(vs, 0, sizeof(*vs));
	memset(prog, 0, sizeof(*prog));
	vs->device = dev;
	vs->type = GS_SHADER_VERTEX;
	for (size_t i = 0; i < count; i++) {
		struct shader_attrib a = attribs[i];
		da_push_back(vs->attribs, &a);
		GLint loc = locs[i];
		da_push_back(prog->attribs, &loc);
	}
	prog->device = dev;
	prog->vertex_shader = vs;
}

static void wb_free_program(struct gs_program *prog, struct gs_shader *vs)
{
	da_free(vs->attribs);
	da_free(prog->attribs);
}

static void test_vao_cache_repeated_and_layout_switch(void **state)
{
	(void)state;
	wb_reset_state();

	gs_device_t dev;
	memset(&dev, 0, sizeof(dev));

	gs_vertbuffer_t *vb = wb_device_vertexbuffer_create(&dev, wb_make_vb_data(4, true, true), GS_DYNAMIC);
	assert_non_null(vb);

	uint16_t *idx1 = bmalloc(sizeof(uint16_t) * 6);
	for (uint16_t i = 0; i < 6; i++)
		idx1[i] = i;
	gs_indexbuffer_t *ib1 = wb_device_indexbuffer_create(&dev, GS_UNSIGNED_SHORT, idx1, 6, GS_DYNAMIC);
	assert_non_null(ib1);

	const struct shader_attrib pos_uv[2] = {
		{.name = "pos", .index = 0, .type = ATTRIB_POSITION},
		{.name = "uv", .index = 0, .type = ATTRIB_TEXCOORD},
	};
	const GLint locs_01[2] = {0, 1};
	const GLint locs_10[2] = {1, 0};

	struct gs_shader vs1, vs2, vs_swapped, vs_missing;
	struct gs_program prog1, prog2, prog_swapped, prog_missing;
	wb_init_program(&prog1, &vs1, &dev, pos_uv, locs_01, 2);
	wb_init_program(&prog2, &vs2, &dev, pos_uv, locs_01, 2);
	wb_init_program(&prog_swapped, &vs_swapped, &dev, pos_uv, locs_10, 2);

	const struct shader_attrib pos_norm[2] = {
		{.name = "pos", .index = 0, .type = ATTRIB_POSITION},
		{.name = "norm", .index = 0, .type = ATTRIB_NORMAL},
	};
	wb_init_program(&prog_missing, &vs_missing, &dev, pos_norm, locs_01, 2);

	wb_reset_counters();

	/* 100 repeated draws with (prog1, vb, ib1): must configure VAO & IB ONCE */
	for (int i = 0; i < 100; i++)
		assert_true(wb_load_vb_buffers(&prog1, vb, ib1));

	assert_int_equal((int)wb_bind_vao_calls, 1);
	assert_int_equal((int)wb_attrib_ptr_calls, 2);
	assert_int_equal((int)wb_enable_attrib_calls, 2);
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 1);
	assert_int_equal((int)wb_bound_vao, (int)vb->vao);
	assert_int_equal((int)wb_vaos[vb->vao].elem_buffer, (int)ib1->buffer);
	assert_int_equal((int)wb_vaos[vb->vao].attribs[0].buffer, (int)vb->vertex_buffer);
	assert_int_equal((int)wb_vaos[vb->vao].attribs[0].size, 4);
	assert_int_equal((int)wb_vaos[vb->vao].attribs[1].buffer, (int)vb->uv_buffers.array[0]);
	assert_int_equal((int)wb_vaos[vb->vao].attribs[1].size, 2);
	assert_true(wb_vaos[vb->vao].attribs[0].enabled);
	assert_true(wb_vaos[vb->vao].attribs[1].enabled);

	/* Second program with identical (pos@0, uv@1) layout: 0 extra GL calls */
	wb_reset_counters();
	for (int i = 0; i < 25; i++)
		assert_true(wb_load_vb_buffers(&prog2, vb, ib1));
	assert_int_equal((int)wb_bind_vao_calls, 0);
	assert_int_equal((int)wb_attrib_ptr_calls, 0);
	assert_int_equal((int)wb_enable_attrib_calls, 0);
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 0);

	/* Program with swapped locations (pos@1, uv@0): reconfigures ONCE then caches */
	wb_reset_counters();
	for (int i = 0; i < 25; i++)
		assert_true(wb_load_vb_buffers(&prog_swapped, vb, ib1));
	assert_int_equal((int)wb_bind_vao_calls, 0);
	assert_int_equal((int)wb_attrib_ptr_calls, 2);
	assert_int_equal((int)wb_enable_attrib_calls, 2);
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 0);
	assert_int_equal((int)wb_vaos[vb->vao].attribs[1].buffer, (int)vb->vertex_buffer);
	assert_int_equal((int)wb_vaos[vb->vao].attribs[0].buffer, (int)vb->uv_buffers.array[0]);

	/* Program requiring missing NORMAL attribute must fail and not poison cache */
	assert_false(wb_load_vb_buffers(&prog_missing, vb, ib1));
	assert_false(wb_load_vb_buffers(&prog_missing, vb, ib1));

	/* Dynamic vertex buffer flush preserves VAO bindings (0 extra attrib calls) */
	wb_gs_vertexbuffer_flush(vb);
	wb_reset_counters();
	assert_true(wb_load_vb_buffers(&prog_swapped, vb, ib1));
	assert_int_equal((int)wb_bind_vao_calls, 0);
	assert_int_equal((int)wb_attrib_ptr_calls, 0);
	assert_int_equal((int)wb_enable_attrib_calls, 0);

	wb_free_program(&prog1, &vs1);
	wb_free_program(&prog2, &vs2);
	wb_free_program(&prog_swapped, &vs_swapped);
	wb_free_program(&prog_missing, &vs_missing);
	wb_gs_indexbuffer_destroy(ib1);
	wb_gs_vertexbuffer_destroy(vb);
}

static void test_vao_cache_ib_invalidation_and_handle_reuse(void **state)
{
	(void)state;
	wb_reset_state();

	gs_device_t dev;
	memset(&dev, 0, sizeof(dev));

	gs_vertbuffer_t *vb1 = wb_device_vertexbuffer_create(&dev, wb_make_vb_data(4, false, true), 0);
	assert_non_null(vb1);

	uint16_t *idx1 = bmalloc(sizeof(uint16_t) * 6);
	uint16_t *idx2 = bmalloc(sizeof(uint16_t) * 6);
	memset(idx1, 0, sizeof(uint16_t) * 6);
	memset(idx2, 0, sizeof(uint16_t) * 6);
	gs_indexbuffer_t *ib1 = wb_device_indexbuffer_create(&dev, GS_UNSIGNED_SHORT, idx1, 6, GS_DYNAMIC);
	gs_indexbuffer_t *ib2 = wb_device_indexbuffer_create(&dev, GS_UNSIGNED_SHORT, idx2, 6, GS_DYNAMIC);
	assert_non_null(ib1);
	assert_non_null(ib2);

	const struct shader_attrib pos_uv[2] = {
		{.name = "pos", .index = 0, .type = ATTRIB_POSITION},
		{.name = "uv", .index = 0, .type = ATTRIB_TEXCOORD},
	};
	const GLint locs[2] = {0, 1};
	struct gs_shader vs;
	struct gs_program prog;
	wb_init_program(&prog, &vs, &dev, pos_uv, locs, 2);

	/* Bind (vb1, ib1) */
	assert_true(wb_load_vb_buffers(&prog, vb1, ib1));
	assert_int_equal((int)wb_vaos[vb1->vao].elem_buffer, (int)ib1->buffer);

	/* Flush ib1 while vb1's VAO is bound: update_buffer unbinds
	 * GL_ELEMENT_ARRAY_BUFFER to 0 on vb1->vao, so next load MUST rebind! */
	wb_gs_indexbuffer_flush(ib1);
	assert_int_equal((int)wb_vaos[vb1->vao].elem_buffer, 0);
	wb_reset_counters();
	assert_true(wb_load_vb_buffers(&prog, vb1, ib1));
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 1);
	assert_int_equal((int)wb_vaos[vb1->vao].elem_buffer, (int)ib1->buffer);
	assert_int_equal((int)wb_bind_vao_calls, 0);
	assert_int_equal((int)wb_attrib_ptr_calls, 0);

	/* Create ib3 while vb1's VAO is bound: init_ib unbinds
	 * GL_ELEMENT_ARRAY_BUFFER to 0, so next load with ib1 MUST rebind! */
	uint16_t *idx3 = bmalloc(sizeof(uint16_t) * 6);
	memset(idx3, 0, sizeof(uint16_t) * 6);
	gs_indexbuffer_t *ib3 = wb_device_indexbuffer_create(&dev, GS_UNSIGNED_SHORT, idx3, 6, 0);
	assert_non_null(ib3);
	assert_int_equal((int)wb_vaos[vb1->vao].elem_buffer, 0);
	wb_reset_counters();
	assert_true(wb_load_vb_buffers(&prog, vb1, ib1));
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 1);
	assert_int_equal((int)wb_vaos[vb1->vao].elem_buffer, (int)ib1->buffer);

	/* Switch to ib2, then non-indexed (NULL), then back to ib2 (stays cached) */
	wb_reset_counters();
	assert_true(wb_load_vb_buffers(&prog, vb1, ib2));
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 1);
	assert_int_equal((int)wb_vaos[vb1->vao].elem_buffer, (int)ib2->buffer);
	assert_true(wb_load_vb_buffers(&prog, vb1, NULL));
	assert_true(wb_load_vb_buffers(&prog, vb1, ib2));
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 1);

	/* Destroy ib2 and recycle its GLuint buffer handle into ib4: MUST rebind */
	GLuint recycled_ib_handle = ib2->buffer;
	wb_gs_indexbuffer_destroy(ib2);
	wb_forced_next_buf_id = recycled_ib_handle;
	uint16_t *idx4 = bmalloc(sizeof(uint16_t) * 6);
	memset(idx4, 0, sizeof(uint16_t) * 6);
	gs_indexbuffer_t *ib4 = wb_device_indexbuffer_create(&dev, GS_UNSIGNED_SHORT, idx4, 6, 0);
	assert_non_null(ib4);
	assert_int_equal((int)ib4->buffer, (int)recycled_ib_handle);
	wb_reset_counters();
	assert_true(wb_load_vb_buffers(&prog, vb1, ib4));
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 1);
	assert_int_equal((int)wb_vaos[vb1->vao].elem_buffer, (int)recycled_ib_handle);

	/* Destroy currently bound vb1 and recycle its GLuint VAO ID into vb2:
	 * shadowed cur_vao MUST be invalidated so vb2 binds and sets up attribs! */
	GLuint recycled_vao = vb1->vao;
	wb_gs_vertexbuffer_destroy(vb1);
	assert_int_equal((int)wb_bound_vao, 0);
	wb_forced_next_vao_id = recycled_vao;
	gs_vertbuffer_t *vb2 = wb_device_vertexbuffer_create(&dev, wb_make_vb_data(4, false, true), 0);
	assert_non_null(vb2);
	assert_int_equal((int)vb2->vao, (int)recycled_vao);

	wb_reset_counters();
	assert_true(wb_load_vb_buffers(&prog, vb2, ib4));
	assert_int_equal((int)wb_bind_vao_calls, 1);
	assert_int_equal((int)wb_attrib_ptr_calls, 2);
	assert_int_equal((int)wb_enable_attrib_calls, 2);
	assert_int_equal((int)wb_bind_elem_buf_nonzero_calls, 1);
	assert_int_equal((int)wb_bound_vao, (int)recycled_vao);

	wb_free_program(&prog, &vs);
	wb_gs_indexbuffer_destroy(ib1);
	wb_gs_indexbuffer_destroy(ib3);
	wb_gs_indexbuffer_destroy(ib4);
	wb_gs_vertexbuffer_destroy(vb2);
}

/* ============================================================================
 * Part 2: Real Mesa OpenGL 4.6 integration tests (VAO layouts, dynamic flush,
 * indexed draws, and cross-thread context handoff)
 * ============================================================================ */

#define RT_SIZE 8

static const char effect_pos_col[] = "uniform float4x4 ViewProj;\n"
				     "struct VertInOut {\n"
				     "\tfloat4 pos : POSITION;\n"
				     "\tfloat4 color : COLOR;\n"
				     "};\n"
				     "VertInOut VS(VertInOut v_in)\n"
				     "{\n"
				     "\tVertInOut v_out;\n"
				     "\tv_out.pos = mul(float4(v_in.pos.xyz, 1.0), ViewProj);\n"
				     "\tv_out.color = v_in.color;\n"
				     "\treturn v_out;\n"
				     "}\n"
				     "float4 PS(VertInOut v_in) : TARGET\n"
				     "{\n"
				     "\treturn v_in.color;\n"
				     "}\n"
				     "technique Draw { pass { vertex_shader = VS(v_in); pixel_shader = PS(v_in); } }\n";

/* Reversed attribute declaration order + distinct input names to exercise
 * different GLSL attribute-location assignment on the SAME vertex buffer. */
static const char effect_col_pos[] =
	"uniform float4x4 ViewProj;\n"
	"struct VertIn {\n"
	"\tfloat4 tint : COLOR;\n"
	"\tfloat4 coord : POSITION;\n"
	"};\n"
	"struct VertOut {\n"
	"\tfloat4 pos : POSITION;\n"
	"\tfloat4 color : COLOR;\n"
	"};\n"
	"VertOut VS(VertIn v_in)\n"
	"{\n"
	"\tVertOut v_out;\n"
	"\tv_out.pos = mul(float4(v_in.coord.xyz, 1.0), ViewProj);\n"
	"\tv_out.color = float4(v_in.tint.bgr, v_in.tint.a);\n"
	"\treturn v_out;\n"
	"}\n"
	"float4 PS(VertOut v_in) : TARGET\n"
	"{\n"
	"\treturn v_in.color;\n"
	"}\n"
	"technique Draw { pass { vertex_shader = VS(v_in); pixel_shader = PS(v_in); } }\n";

static const char effect_pos_only[] = "uniform float4x4 ViewProj;\n"
				      "uniform float4 solid_color;\n"
				      "struct VertInOut {\n"
				      "\tfloat4 pos : POSITION;\n"
				      "};\n"
				      "VertInOut VS(VertInOut v_in)\n"
				      "{\n"
				      "\tVertInOut v_out;\n"
				      "\tv_out.pos = mul(float4(v_in.pos.xyz, 1.0), ViewProj);\n"
				      "\treturn v_out;\n"
				      "}\n"
				      "float4 PS(VertInOut v_in) : TARGET\n"
				      "{\n"
				      "\treturn solid_color;\n"
				      "}\n"
				      "technique Draw { pass { vertex_shader = VS(v_in); pixel_shader = PS(v_in); } }\n";

static bool display_set(void)
{
	return getenv("DISPLAY") || getenv("WAYLAND_DISPLAY");
}

static bool close_u8(uint8_t a, uint8_t b)
{
	return a > b ? (a - b) <= 2 : (b - a) <= 2;
}

static void assert_pixel_rgba(gs_texrender_t *rt, gs_stagesurf_t *stage, uint8_t r, uint8_t g, uint8_t b, uint8_t a)
{
	gs_texture_t *tex = gs_texrender_get_texture(rt);
	assert_non_null(tex);
	gs_stage_texture(stage, tex);
	uint8_t *data = NULL;
	uint32_t linesize = 0;
	assert_true(gs_stagesurface_map(stage, &data, &linesize));
	const uint8_t *px = data + (RT_SIZE / 2) * linesize + (RT_SIZE / 2) * 4;
	if (!close_u8(px[0], r) || !close_u8(px[1], g) || !close_u8(px[2], b) || !close_u8(px[3], a)) {
		fprintf(stderr, "pixel mismatch: got (%u,%u,%u,%u), expected (%u,%u,%u,%u)\n", px[0], px[1], px[2],
			px[3], r, g, b, a);
		gs_stagesurface_unmap(stage);
		fail();
	}
	gs_stagesurface_unmap(stage);
}

static struct gs_vb_data *make_two_tri_vb_data(uint32_t color0, uint32_t color1)
{
	struct gs_vb_data *vbd = gs_vbdata_create();
	vbd->num = 6;
	vbd->points = bzalloc(sizeof(struct vec3) * 6);
	vbd->colors = bzalloc(sizeof(uint32_t) * 6);
	/* First triangle (indices 0,1,2) covers [0..RT_SIZE] x [0..RT_SIZE] */
	vec3_set(&vbd->points[0], 0.0f, 0.0f, 0.0f);
	vec3_set(&vbd->points[1], (float)RT_SIZE * 2.0f, 0.0f, 0.0f);
	vec3_set(&vbd->points[2], 0.0f, (float)RT_SIZE * 2.0f, 0.0f);
	vbd->colors[0] = color0;
	vbd->colors[1] = color0;
	vbd->colors[2] = color0;
	/* Second triangle (indices 3,4,5) covers same region with color1 */
	vec3_set(&vbd->points[3], 0.0f, 0.0f, 0.0f);
	vec3_set(&vbd->points[4], (float)RT_SIZE * 2.0f, 0.0f, 0.0f);
	vec3_set(&vbd->points[5], 0.0f, (float)RT_SIZE * 2.0f, 0.0f);
	vbd->colors[3] = color1;
	vbd->colors[4] = color1;
	vbd->colors[5] = color1;
	return vbd;
}

static void draw_with_vb_ib(gs_texrender_t *rt, gs_effect_t *effect, gs_vertbuffer_t *vb, gs_indexbuffer_t *ib,
			    uint32_t count)
{
	struct vec4 clear_color;
	vec4_zero(&clear_color);

	gs_texrender_reset(rt);
	assert_true(gs_texrender_begin(rt, RT_SIZE, RT_SIZE));
	gs_ortho(0.0f, (float)RT_SIZE, 0.0f, (float)RT_SIZE, -100.0f, 100.0f);
	gs_matrix_push();
	gs_matrix_identity();
	gs_set_cull_mode(GS_NEITHER);
	gs_enable_depth_test(false);
	gs_enable_blending(false);
	gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);

	while (gs_effect_loop(effect, "Draw")) {
		gs_load_vertexbuffer(vb);
		gs_load_indexbuffer(ib);
		gs_draw(GS_TRIS, 0, count);
	}

	gs_matrix_pop();
	gs_texrender_end(rt);
}

static void test_gl_real_vao_indexed_and_flush(void **state)
{
	(void)state;

	graphics_t *graphics = NULL;
	if (gs_create(&graphics, GRAPHICS_MODULE_PATH, 0) != GS_SUCCESS) {
		if (display_set()) {
			fprintf(stderr, "gs_create failed with a display set\n");
			fail();
		}
		skip();
	}

	gs_enter_context(graphics);

	char *err = NULL;
	gs_effect_t *ef_pc = gs_effect_create(effect_pos_col, NULL, &err);
	if (!ef_pc)
		fprintf(stderr, "ef_pc failed: %s\n", err ? err : "(none)");
	bfree(err);
	assert_non_null(ef_pc);

	err = NULL;
	gs_effect_t *ef_cp = gs_effect_create(effect_col_pos, NULL, &err);
	if (!ef_cp)
		fprintf(stderr, "ef_cp failed: %s\n", err ? err : "(none)");
	bfree(err);
	assert_non_null(ef_cp);

	err = NULL;
	gs_effect_t *ef_pos = gs_effect_create(effect_pos_only, NULL, &err);
	if (!ef_pos)
		fprintf(stderr, "ef_pos failed: %s\n", err ? err : "(none)");
	bfree(err);
	assert_non_null(ef_pos);

	gs_texrender_t *rt = gs_texrender_create(GS_RGBA_UNORM, GS_ZS_NONE);
	gs_stagesurf_t *stage = gs_stagesurface_create(RT_SIZE, RT_SIZE, GS_RGBA_UNORM);
	assert_non_null(rt);
	assert_non_null(stage);

	/* ABGR packed uint32_t: red = 0xFF0000FF, green = 0xFF00FF00, blue = 0xFFFF0000 */
	const uint32_t col_red = 0xFF0000FFu;
	const uint32_t col_green = 0xFF00FF00u;
	const uint32_t col_blue = 0xFFFF0000u;
	const uint32_t col_yellow = 0xFF00FFFFu;

	gs_vertbuffer_t *vb = gs_vertexbuffer_create(make_two_tri_vb_data(col_red, col_blue), GS_DYNAMIC);
	assert_non_null(vb);

	uint16_t *i1 = bmalloc(sizeof(uint16_t) * 3);
	i1[0] = 0;
	i1[1] = 1;
	i1[2] = 2;
	gs_indexbuffer_t *ib1 = gs_indexbuffer_create(GS_UNSIGNED_SHORT, i1, 3, GS_DYNAMIC);

	uint16_t *i2 = bmalloc(sizeof(uint16_t) * 3);
	i2[0] = 3;
	i2[1] = 4;
	i2[2] = 5;
	gs_indexbuffer_t *ib2 = gs_indexbuffer_create(GS_UNSIGNED_SHORT, i2, 3, GS_DYNAMIC);
	assert_non_null(ib1);
	assert_non_null(ib2);

	/* 1. Repeated indexed draws with (vb, ib1) -> red */
	for (int r = 0; r < 5; r++)
		draw_with_vb_ib(rt, ef_pc, vb, ib1, 3);
	assert_pixel_rgba(rt, stage, 255, 0, 0, 255);

	/* 2. Switch to ib2 on the SAME vb -> blue */
	draw_with_vb_ib(rt, ef_pc, vb, ib2, 3);
	assert_pixel_rgba(rt, stage, 0, 0, 255, 255);

	/* 3. Flush ib2 to indices {0,1,2} while vb VAO is bound -> MUST rebind IB and render red */
	uint16_t *ib2_data = gs_indexbuffer_get_data(ib2);
	ib2_data[0] = 0;
	ib2_data[1] = 1;
	ib2_data[2] = 2;
	gs_indexbuffer_flush(ib2);
	draw_with_vb_ib(rt, ef_pc, vb, ib2, 3);
	assert_pixel_rgba(rt, stage, 255, 0, 0, 255);

	/* 4. Create a new ib3 while vb VAO is bound -> MUST still render ib1 (red) cleanly */
	uint16_t *i3 = bmalloc(sizeof(uint16_t) * 3);
	i3[0] = 3;
	i3[1] = 4;
	i3[2] = 5;
	gs_indexbuffer_t *ib3 = gs_indexbuffer_create(GS_UNSIGNED_SHORT, i3, 3, 0);
	assert_non_null(ib3);
	draw_with_vb_ib(rt, ef_pc, vb, ib1, 3);
	assert_pixel_rgba(rt, stage, 255, 0, 0, 255);

	/* 5. Switch to reversed-layout effect (ef_cp swaps R & B): red vertex color -> blue output */
	draw_with_vb_ib(rt, ef_cp, vb, ib1, 3);
	assert_pixel_rgba(rt, stage, 0, 0, 255, 255);

	/* 6. Switch to position-only effect (ef_pos) with solid green */
	struct vec4 solid_green;
	vec4_set(&solid_green, 0.0f, 1.0f, 0.0f, 1.0f);
	gs_effect_set_vec4(gs_effect_get_param_by_name(ef_pos, "solid_color"), &solid_green);
	draw_with_vb_ib(rt, ef_pos, vb, NULL, 3);
	assert_pixel_rgba(rt, stage, 0, 255, 0, 255);

	/* 7. Switch back to ef_pc + flush dynamic VB colors to green -> green */
	struct gs_vb_data *vbd = gs_vertexbuffer_get_data(vb);
	vbd->colors[0] = col_green;
	vbd->colors[1] = col_green;
	vbd->colors[2] = col_green;
	gs_vertexbuffer_flush(vb);
	draw_with_vb_ib(rt, ef_pc, vb, ib1, 3);
	assert_pixel_rgba(rt, stage, 0, 255, 0, 255);

	/* 8. Flush direct with yellow -> yellow */
	struct gs_vb_data *direct_vbd = make_two_tri_vb_data(col_yellow, col_blue);
	gs_vertexbuffer_flush_direct(vb, direct_vbd);
	gs_vbdata_destroy(direct_vbd);
	draw_with_vb_ib(rt, ef_pc, vb, ib1, 3);
	assert_pixel_rgba(rt, stage, 255, 255, 0, 255);

	/* 9. Destroy currently-bound VB & recreate new VB with blue -> blue */
	gs_vertexbuffer_destroy(vb);
	vb = gs_vertexbuffer_create(make_two_tri_vb_data(col_blue, col_red), 0);
	assert_non_null(vb);
	draw_with_vb_ib(rt, ef_pc, vb, ib1, 3);
	assert_pixel_rgba(rt, stage, 0, 0, 255, 255);

	gs_indexbuffer_destroy(ib3);
	gs_indexbuffer_destroy(ib2);
	gs_indexbuffer_destroy(ib1);
	gs_vertexbuffer_destroy(vb);
	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(rt);
	gs_effect_destroy(ef_pos);
	gs_effect_destroy(ef_cp);
	gs_effect_destroy(ef_pc);

	gs_leave_context();
	gs_destroy(graphics);
}

struct gl_handoff_args {
	graphics_t *graphics;
	uint8_t r, g, b;
	bool ok;
};

static void *gl_handoff_worker(void *arg)
{
	struct gl_handoff_args *a = arg;
	gs_enter_context(a->graphics);

	char *err = NULL;
	gs_effect_t *ef = gs_effect_create(effect_pos_only, NULL, &err);
	bfree(err);
	if (!ef) {
		gs_leave_context();
		return NULL;
	}

	gs_texrender_t *rt = gs_texrender_create(GS_RGBA_UNORM, GS_ZS_NONE);
	gs_stagesurf_t *stage = gs_stagesurface_create(RT_SIZE, RT_SIZE, GS_RGBA_UNORM);
	gs_vertbuffer_t *vb = gs_vertexbuffer_create(make_two_tri_vb_data(0xFFFFFFFFu, 0xFFFFFFFFu), 0);

	struct vec4 c;
	vec4_set(&c, (float)a->r / 255.0f, (float)a->g / 255.0f, (float)a->b / 255.0f, 1.0f);
	gs_effect_set_vec4(gs_effect_get_param_by_name(ef, "solid_color"), &c);

	draw_with_vb_ib(rt, ef, vb, NULL, 3);

	gs_texture_t *tex = gs_texrender_get_texture(rt);
	gs_stage_texture(stage, tex);
	uint8_t *data = NULL;
	uint32_t linesize = 0;
	if (gs_stagesurface_map(stage, &data, &linesize)) {
		const uint8_t *px = data + (RT_SIZE / 2) * linesize + (RT_SIZE / 2) * 4;
		a->ok = close_u8(px[0], a->r) && close_u8(px[1], a->g) && close_u8(px[2], a->b) && close_u8(px[3], 255);
		gs_stagesurface_unmap(stage);
	}

	gs_vertexbuffer_destroy(vb);
	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(rt);
	gs_effect_destroy(ef);
	gs_leave_context();
	return NULL;
}

static void test_gl_cross_thread_context_handoff(void **state)
{
	(void)state;

	graphics_t *graphics = NULL;
	if (gs_create(&graphics, GRAPHICS_MODULE_PATH, 0) != GS_SUCCESS) {
		if (display_set()) {
			fprintf(stderr, "gs_create failed with a display set\n");
			fail();
		}
		skip();
	}

	for (int round = 0; round < 6; round++) {
		/* Main thread acquires, draws, and releases context */
		struct gl_handoff_args main_args = {
			.graphics = graphics,
			.r = (uint8_t)(round % 2 ? 255 : 0),
			.g = (uint8_t)(round % 2 ? 0 : 255),
			.b = 0,
			.ok = false,
		};
		gl_handoff_worker(&main_args);
		assert_true(main_args.ok);

		/* Worker thread MUST be able to acquire context with zero EGL_BAD_ACCESS */
		struct gl_handoff_args worker_args = {
			.graphics = graphics,
			.r = 0,
			.g = (uint8_t)(round % 2 ? 255 : 0),
			.b = 255,
			.ok = false,
		};
		pthread_t tid;
		assert_int_equal(pthread_create(&tid, NULL, gl_handoff_worker, &worker_args), 0);
		assert_int_equal(pthread_join(tid, NULL), 0);
		assert_true(worker_args.ok);
	}

	gs_destroy(graphics);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_vao_cache_repeated_and_layout_switch),
		cmocka_unit_test(test_vao_cache_ib_invalidation_and_handle_reuse),
		cmocka_unit_test(test_gl_real_vao_indexed_and_flush),
		cmocka_unit_test(test_gl_cross_thread_context_handoff),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
