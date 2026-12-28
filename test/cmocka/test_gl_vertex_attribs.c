/* A vertex array object (VAO) keeps the buffer, the format and the enabled
 * flag of every vertex attribute, but load_vb_buffers() (libobs-opengl
 * gl-vertexbuffer.c.h) set them all again on every draw: four GL calls for
 * each attribute (#6561).
 *
 * The test runs the real functions on a small model of GL, which needs no
 * display. The model keeps the state of each VAO and counts the calls. The
 * state that a draw sees must be the one that setting every attribute on
 * every draw gives. replay() is that reference. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

/* Release builds do not check the calls of a draw. Check them here, so that a
 * call that fails is covered too. */
#define OBS_GL_CHECK_ERRORS
#include "libobs-opengl/gl-helpers.c.h"
#include "libobs-opengl/gl-vertexbuffer.c.h"

/* gl_copy_fbo() in gl-helpers.c.h needs it, and no test here copies one. */
struct fbo_info *get_fbo(gs_texture_t *tex, uint32_t width, uint32_t height)
{
	(void)tex;
	(void)width;
	(void)height;
	fail();
	return NULL;
}

#define MODEL_ATTRIBS 32
#define MODEL_VAOS 64

struct attrib_state {
	bool enabled;
	GLuint buffer;
	GLint width;
	GLenum type;
	GLboolean normalized;
	GLsizei stride;
	const void *offset;
};

struct vao_state {
	struct attrib_state attribs[MODEL_ATTRIBS];
	GLuint element_buffer;
};

static struct vao_state vaos[MODEL_VAOS];
static GLuint bound_vao, bound_array_buffer;
static GLuint next_buffer = 1, next_vao = 1;
static unsigned pointer_calls, enable_calls, array_buffer_binds;
static GLenum pending_error;
static bool fail_next_pointer, fail_next_enable;
static uint8_t mapped[4096];

static GLenum APIENTRY model_get_error(void)
{
	GLenum error = pending_error;
	pending_error = GL_NO_ERROR;
	return error;
}

static void APIENTRY model_gen_buffers(GLsizei n, GLuint *buffers)
{
	for (GLsizei i = 0; i < n; i++)
		buffers[i] = next_buffer++;
}

static void APIENTRY model_delete_buffers(GLsizei n, const GLuint *buffers)
{
	(void)n;
	(void)buffers;
}

static void APIENTRY model_bind_buffer(GLenum target, GLuint buffer)
{
	if (target == GL_ELEMENT_ARRAY_BUFFER) {
		vaos[bound_vao].element_buffer = buffer;
	} else {
		assert_int_equal(target, GL_ARRAY_BUFFER);
		bound_array_buffer = buffer;
		array_buffer_binds++;
	}
}

static void APIENTRY model_buffer_data(GLenum target, GLsizeiptr size, const void *data, GLenum usage)
{
	(void)target;
	(void)size;
	(void)data;
	(void)usage;
}

static void *APIENTRY model_map_buffer_range(GLenum target, GLintptr offset, GLsizeiptr size, GLbitfield access)
{
	(void)target;
	(void)offset;
	(void)access;
	assert_true((size_t)size <= sizeof(mapped));
	return mapped;
}

static GLboolean APIENTRY model_unmap_buffer(GLenum target)
{
	(void)target;
	return GL_TRUE;
}

static void APIENTRY model_gen_vertex_arrays(GLsizei n, GLuint *arrays)
{
	for (GLsizei i = 0; i < n; i++) {
		assert_true(next_vao < MODEL_VAOS);
		arrays[i] = next_vao++;
	}
}

static void APIENTRY model_delete_vertex_arrays(GLsizei n, const GLuint *arrays)
{
	for (GLsizei i = 0; i < n; i++)
		memset(&vaos[arrays[i]], 0, sizeof(vaos[0]));
}

static void APIENTRY model_bind_vertex_array(GLuint array)
{
	assert_true(array < MODEL_VAOS);
	bound_vao = array;
}

static void APIENTRY model_vertex_attrib_pointer(GLuint id, GLint width, GLenum type, GLboolean normalized,
						 GLsizei stride, const void *offset)
{
	assert_true(id < MODEL_ATTRIBS);
	pointer_calls++;
	if (fail_next_pointer) {
		fail_next_pointer = false;
		pending_error = GL_OUT_OF_MEMORY;
		return;
	}

	struct attrib_state *attrib = &vaos[bound_vao].attribs[id];
	attrib->buffer = bound_array_buffer;
	attrib->width = width;
	attrib->type = type;
	attrib->normalized = normalized;
	attrib->stride = stride;
	attrib->offset = offset;
}

static void APIENTRY model_enable_vertex_attrib_array(GLuint id)
{
	assert_true(id < MODEL_ATTRIBS);
	enable_calls++;
	if (fail_next_enable) {
		fail_next_enable = false;
		pending_error = GL_OUT_OF_MEMORY;
		return;
	}
	vaos[bound_vao].attribs[id].enabled = true;
}

static int setup(void **state)
{
	(void)state;
	memset(vaos, 0, sizeof(vaos));
	bound_vao = bound_array_buffer = 0;
	next_buffer = next_vao = 1;
	pointer_calls = enable_calls = array_buffer_binds = 0;
	pending_error = GL_NO_ERROR;
	fail_next_pointer = fail_next_enable = false;

	glad_glGetError = model_get_error;
	glad_glGenBuffers = model_gen_buffers;
	glad_glDeleteBuffers = model_delete_buffers;
	glad_glBindBuffer = model_bind_buffer;
	glad_glBufferData = model_buffer_data;
	glad_glMapBufferRange = model_map_buffer_range;
	glad_glUnmapBuffer = model_unmap_buffer;
	glad_glGenVertexArrays = model_gen_vertex_arrays;
	glad_glDeleteVertexArrays = model_delete_vertex_arrays;
	glad_glBindVertexArray = model_bind_vertex_array;
	glad_glVertexAttribPointer = model_vertex_attrib_pointer;
	glad_glEnableVertexAttribArray = model_enable_vertex_attrib_array;
	return 0;
}

/* ------------------------------------------------------------------------- */

#define MAX_LAYOUT 5

struct layout {
	size_t num;
	struct shader_attrib attribs[MAX_LAYOUT];
	GLint locations[MAX_LAYOUT];
};

/* Position and texture coordinates, as almost every effect of OBS has them. */
static struct layout sprite = {2, {{.type = ATTRIB_POSITION}, {.type = ATTRIB_TEXCOORD}}, {0, 1}};

static bool draw(struct layout *layout, gs_vertbuffer_t *vb, struct gs_index_buffer *ib)
{
	struct gs_shader shader = {0};
	struct gs_program program = {0};

	shader.attribs.array = layout->attribs;
	shader.attribs.num = layout->num;
	program.vertex_shader = &shader;
	program.attribs.array = layout->locations;
	program.attribs.num = layout->num;
	return load_vb_buffers(&program, vb, ib);
}

/* What setting every attribute of the layout does to the state of a VAO. */
static void replay(struct vao_state *vao, const struct layout *layout, const gs_vertbuffer_t *vb)
{
	for (size_t i = 0; i < layout->num; i++) {
		struct attrib_state *attrib = &vao->attribs[layout->locations[i]];
		const size_t index = layout->attribs[i].index;

		*attrib = (struct attrib_state){.enabled = true, .width = 4, .type = GL_FLOAT, .normalized = GL_TRUE};
		switch (layout->attribs[i].type) {
		case ATTRIB_POSITION:
			attrib->buffer = vb->vertex_buffer;
			break;
		case ATTRIB_NORMAL:
			attrib->buffer = vb->normal_buffer;
			break;
		case ATTRIB_TANGENT:
			attrib->buffer = vb->tangent_buffer;
			break;
		case ATTRIB_COLOR:
			attrib->buffer = vb->color_buffer;
			attrib->type = GL_UNSIGNED_BYTE;
			break;
		case ATTRIB_TEXCOORD:
			attrib->buffer = vb->uv_buffers.array[index];
			attrib->width = (GLint)vb->uv_sizes.array[index];
			break;
		default:
			fail();
		}
	}
}

static void assert_vao(const struct vao_state *expected, const gs_vertbuffer_t *vb)
{
	const struct vao_state *actual = &vaos[vb->vao];

	assert_int_equal(bound_vao, vb->vao);
	assert_int_equal(bound_array_buffer, 0);
	assert_int_equal(actual->element_buffer, expected->element_buffer);
	for (size_t i = 0; i < MODEL_ATTRIBS; i++) {
		const struct attrib_state *a = &actual->attribs[i], *e = &expected->attribs[i];
		assert_int_equal(a->enabled, e->enabled);
		assert_int_equal(a->buffer, e->buffer);
		assert_int_equal(a->width, e->width);
		assert_int_equal(a->type, e->type);
		assert_int_equal(a->normalized, e->normalized);
		assert_int_equal(a->stride, e->stride);
		assert_ptr_equal(a->offset, e->offset);
	}
}

/* A buffer with every kind of attribute and texture coordinates of the widths
 * 2, 4 and 3. */
static gs_vertbuffer_t *create_full(void)
{
	static const size_t widths[] = {2, 4, 3};
	const size_t num = 4;
	struct gs_vb_data *data = gs_vbdata_create();

	data->num = num;
	data->points = bzalloc(num * sizeof(struct vec3));
	data->normals = bzalloc(num * sizeof(struct vec3));
	data->tangents = bzalloc(num * sizeof(struct vec3));
	data->colors = bzalloc(num * sizeof(uint32_t));
	data->num_tex = 3;
	data->tvarray = bzalloc(3 * sizeof(struct gs_tvertarray));
	for (size_t i = 0; i < 3; i++) {
		data->tvarray[i].width = widths[i];
		data->tvarray[i].array = bzalloc(num * widths[i] * sizeof(float));
	}

	gs_vertbuffer_t *vb = device_vertexbuffer_create(NULL, data, GS_DYNAMIC);
	assert_non_null(vb);
	return vb;
}

/* ------------------------------------------------------------------------- */

static void drawing_again_sets_no_attribute_again(void **state)
{
	(void)state;
	gs_vertbuffer_t *vb = create_full();
	struct vao_state expected = {0};

	assert_true(draw(&sprite, vb, NULL));
	replay(&expected, &sprite, vb);
	assert_vao(&expected, vb);
	assert_int_equal(pointer_calls, 2);
	assert_int_equal(enable_calls, 2);

	array_buffer_binds = 0;
	for (int i = 0; i < 100; i++) {
		/* New vertices keep the buffer, so they change no attribute. */
		gs_vertexbuffer_flush(vb);
		const unsigned flush_binds = array_buffer_binds;
		assert_true(draw(&sprite, vb, NULL));
		assert_int_equal(array_buffer_binds, flush_binds);
		assert_vao(&expected, vb);
	}
	printf("100 more draws: %u glVertexAttribPointer, %u glEnableVertexAttribArray\n", pointer_calls - 2,
	       enable_calls - 2);
	assert_int_equal(pointer_calls, 2);
	assert_int_equal(enable_calls, 2);

	gs_vertexbuffer_destroy(vb);
}

static void each_vertex_buffer_has_its_own_attributes(void **state)
{
	(void)state;
	gs_vertbuffer_t *a = create_full(), *b = create_full();
	struct vao_state expected_a = {0}, expected_b = {0};

	replay(&expected_a, &sprite, a);
	replay(&expected_b, &sprite, b);
	for (int i = 0; i < 3; i++) {
		assert_true(draw(&sprite, a, NULL));
		assert_vao(&expected_a, a);
		assert_true(draw(&sprite, b, NULL));
		assert_vao(&expected_b, b);
	}
	assert_int_equal(pointer_calls, 4);

	gs_vertexbuffer_destroy(a);
	gs_vertexbuffer_destroy(b);
}

/* Programs give their attributes any location. The model checks the whole VAO
 * after each draw, with the locations that only earlier programs used. */
static void any_order_of_layouts_gives_the_same_state(void **state)
{
	(void)state;
	static const struct shader_attrib kinds[] = {
		{.type = ATTRIB_POSITION},
		{.type = ATTRIB_NORMAL},
		{.type = ATTRIB_TANGENT},
		{.type = ATTRIB_COLOR},
		{.type = ATTRIB_TEXCOORD, .index = 0},
		{.type = ATTRIB_TEXCOORD, .index = 1},
		{.type = ATTRIB_TEXCOORD, .index = 2},
	};
	/* The locations 15 to 17 are on both sides of the 16 that every GL has. */
	static const GLint locations[] = {0, 1, 2, 3, 15, 16, 17};
	enum { LAYOUTS = 12, BUFFERS = 3, DRAWS = 4000 };
	struct layout layouts[LAYOUTS] = {0};
	gs_vertbuffer_t *vbs[BUFFERS];
	struct vao_state expected[BUFFERS] = {0};
	struct gs_index_buffer ibs[2] = {{.buffer = 1001}, {.buffer = 1002}};
	uint32_t seed = 6561;

#define NEXT(n) ((seed = seed * 1664525u + 1013904223u) >> 16) % (uint32_t)(n)
	for (size_t i = 0; i < LAYOUTS; i++) {
		const size_t first = NEXT(7);
		layouts[i].num = 1 + NEXT(MAX_LAYOUT);
		for (size_t j = 0; j < layouts[i].num; j++) {
			layouts[i].attribs[j] = kinds[NEXT(7)];
			layouts[i].locations[j] = locations[(first + j) % 7];
		}
	}
	for (size_t i = 0; i < BUFFERS; i++)
		vbs[i] = create_full();

	for (int i = 0; i < DRAWS; i++) {
		const size_t b = NEXT(BUFFERS);
		struct layout *layout = &layouts[NEXT(LAYOUTS)];
		const size_t ib = NEXT(3);

		assert_true(draw(layout, vbs[b], ib < 2 ? &ibs[ib] : NULL));
		replay(&expected[b], layout, vbs[b]);
		if (ib < 2)
			expected[b].element_buffer = ibs[ib].buffer;
		assert_vao(&expected[b], vbs[b]);
	}
#undef NEXT

	for (size_t i = 0; i < BUFFERS; i++)
		gs_vertexbuffer_destroy(vbs[i]);
}

static void a_failed_call_is_tried_again(void **state)
{
	(void)state;
	bool *const failures[] = {&fail_next_pointer, &fail_next_enable};

	for (size_t i = 0; i < 2; i++) {
		gs_vertbuffer_t *vb = create_full();
		struct vao_state expected = {0};

		*failures[i] = true;
		assert_false(draw(&sprite, vb, NULL));
		assert_int_equal(bound_array_buffer, 0);

		assert_true(draw(&sprite, vb, NULL));
		replay(&expected, &sprite, vb);
		assert_vao(&expected, vb);
		gs_vertexbuffer_destroy(vb);
	}
}

/* A location that worked before must not count as set after a later program
 * failed to change it. */
static void a_failed_change_is_tried_again(void **state)
{
	(void)state;
	struct layout swapped = {2, {{.type = ATTRIB_TEXCOORD}, {.type = ATTRIB_POSITION}}, {0, 1}};
	gs_vertbuffer_t *vb = create_full();
	struct vao_state expected = {0};

	assert_true(draw(&sprite, vb, NULL));
	fail_next_enable = true;
	assert_false(draw(&swapped, vb, NULL));

	assert_true(draw(&sprite, vb, NULL));
	replay(&expected, &sprite, vb);
	assert_vao(&expected, vb);
	gs_vertexbuffer_destroy(vb);
}

static void a_missing_attribute_still_fails(void **state)
{
	(void)state;
	struct layout missing = {1, {{.type = ATTRIB_TEXCOORD, .index = 3}}, {1}};
	gs_vertbuffer_t *vb = create_full();

	assert_true(draw(&sprite, vb, NULL));
	assert_false(draw(&missing, vb, NULL));
	assert_false(draw(&missing, vb, NULL));
	assert_int_equal(pointer_calls, 2);
	gs_vertexbuffer_destroy(vb);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(drawing_again_sets_no_attribute_again, setup),
		cmocka_unit_test_setup(each_vertex_buffer_has_its_own_attributes, setup),
		cmocka_unit_test_setup(any_order_of_layouts_gives_the_same_state, setup),
		cmocka_unit_test_setup(a_failed_call_is_tried_again, setup),
		cmocka_unit_test_setup(a_failed_change_is_tried_again, setup),
		cmocka_unit_test_setup(a_missing_attribute_still_fails, setup),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
