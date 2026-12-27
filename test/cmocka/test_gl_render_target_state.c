/* #8040: what the OpenGL backend's device keeps about its render target and
 * depth buffer (libobs-opengl gl-subsystem.c.h).
 *
 * - Every side of a cube render target shares the texture's framebuffer.
 *   attach_rendertarget() compared only the texture, so after the first side
 *   the others were never attached, and each draw went to that first side.
 * - A framebuffer forgets its attachments when the device moves to another
 *   one. Its depth buffer stayed attached in GL all the same: set again
 *   without one, the target was still drawn with the old depth buffer.
 * - Destroying the current render target or depth buffer left the device
 *   with a pointer to it. gs_get_render_target() returned it,
 *   gs_set_viewport() read it, and a new object at the same address counted
 *   as already set, so it was not attached.
 *
 * Runs libobs-opengl on whatever GL the display has (Mesa's software GL under
 * xvfb-run in CI) and skips without a display. */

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
#include <graphics/vec4.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/dstr.h>

#define SIZE 4
#define FACES 6

#define VERT_IN_OUT           \
	"struct VertInOut {\n" \
	"\tfloat4 pos : POSITION;\n" \
	"};\n"

static const char vertex_text[] = "uniform float4x4 ViewProj;\n" VERT_IN_OUT "VertInOut main(VertInOut vert_in)\n"
				  "{\n"
				  "\tVertInOut vert_out;\n"
				  "\tvert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);\n"
				  "\treturn vert_out;\n"
				  "}\n";

/* The axis of each side, in the order of gs_set_cube_render_target(). */
static const char *const face_axes[FACES] = {
	"float3(1.0, 0.0, 0.0)",  "float3(-1.0, 0.0, 0.0)", "float3(0.0, 1.0, 0.0)",
	"float3(0.0, -1.0, 0.0)", "float3(0.0, 0.0, 1.0)",  "float3(0.0, 0.0, -1.0)",
};

/* One color per side, without alpha. */
static const uint32_t face_colors[FACES] = {0x0000ff, 0x00ff00, 0xff0000, 0x00ffff, 0xff00ff, 0xffff00};

#define GREEN 0x00ff00
#define BLUE 0xff0000
#define WHITE 0xffffff

static graphics_t *graphics;
static gs_stagesurf_t *stage;
static gs_shader_t *vs;
static gs_shader_t *solid;
static int errors_logged;

static void count_errors(int level, const char *format, va_list args, void *param)
{
	UNUSED_PARAMETER(param);
	if (level == LOG_ERROR)
		errors_logged++;
	if (level <= LOG_WARNING) {
		vfprintf(stderr, format, args);
		fputc('\n', stderr);
	}
}

static int create_device(void **state)
{
	(void)state;

	base_set_log_handler(count_errors, NULL);
	if (gs_create(&graphics, GRAPHICS_MODULE_PATH, 0) != GS_SUCCESS) {
		graphics = NULL;
		if (getenv("DISPLAY") || getenv("WAYLAND_DISPLAY")) {
			fprintf(stderr, "gs_create failed with a display set\n");
			return -1;
		}
		return 0;
	}
	gs_enter_context(graphics);
	stage = gs_stagesurface_create(SIZE, SIZE, GS_RGBA);
	vs = gs_vertexshader_create(vertex_text, "vertex", NULL);
	solid = gs_pixelshader_create(VERT_IN_OUT "float4 main(VertInOut vert_in) : TARGET\n"
						  "{\n"
						  "\treturn float4(1.0, 1.0, 1.0, 1.0);\n"
						  "}\n",
				      "solid", NULL);
	return stage && vs && solid ? 0 : -1;
}

static int destroy_device(void **state)
{
	(void)state;

	if (graphics) {
		gs_shader_destroy(solid);
		gs_shader_destroy(vs);
		gs_stagesurface_destroy(stage);
		gs_leave_context();
		gs_destroy(graphics);
	}
	return 0;
}

static int begin_test(void **state)
{
	(void)state;
	errors_logged = 0;
	return 0;
}

static void need_device(void)
{
	if (!graphics)
		skip();
}

static gs_texture_t *render_target(void)
{
	gs_texture_t *tex = gs_texture_create(SIZE, SIZE, GS_RGBA, 1, NULL, GS_RENDER_TARGET);
	assert_non_null(tex);
	return tex;
}

static void clear_to(uint32_t rgb)
{
	struct vec4 color;
	vec4_from_rgba(&color, rgb | 0xff000000);
	gs_set_viewport(0, 0, SIZE, SIZE);
	gs_clear(GS_CLEAR_COLOR | GS_CLEAR_DEPTH, &color, 0.0f, 0);
}

/* The middle pixel of a 2D render target, without its alpha. */
static uint32_t read_middle(gs_texture_t *tex)
{
	gs_stage_texture(stage, tex);
	uint8_t *mapped;
	uint32_t linesize;
	assert_true(gs_stagesurface_map(stage, &mapped, &linesize));
	uint32_t color;
	memcpy(&color, mapped + (size_t)(SIZE / 2) * linesize + (SIZE / 2) * 4, 4);
	gs_stagesurface_unmap(stage);
	return color & 0xffffff;
}

/* Draws a white square over the current target, as the core's render loop
 * sets things up (no core runs here). */
static void draw_white(bool depth_test)
{
	gs_ortho(0.0f, (float)SIZE, 0.0f, (float)SIZE, -100.0f, 100.0f);
	gs_set_cull_mode(GS_NEITHER);
	gs_enable_depth_test(depth_test);
	gs_depth_function(GS_LESS);
	gs_blend_state_push();
	gs_enable_blending(false);
	gs_load_vertexshader(vs);
	gs_load_pixelshader(solid);
	gs_draw_sprite(NULL, 0, SIZE, SIZE);
	gs_load_pixelshader(NULL);
	gs_load_vertexshader(NULL);
	gs_blend_state_pop();
	gs_enable_depth_test(false);
}

/* The color of one side, sampled along its axis into a 2D target. */
static uint32_t read_face(gs_texture_t *cube, gs_texture_t *target, int face)
{
	struct dstr text = {0};
	dstr_printf(&text,
		    "uniform texture_cube image;\n"
		    "sampler_state def_sampler {\n"
		    "\tFilter   = Point;\n"
		    "\tAddressU = Clamp;\n"
		    "\tAddressV = Clamp;\n"
		    "\tAddressW = Clamp;\n"
		    "};\n" VERT_IN_OUT "float4 main(VertInOut vert_in) : TARGET\n"
		    "{\n"
		    "\treturn image.Sample(def_sampler, %s);\n"
		    "}\n",
		    face_axes[face]);
	gs_shader_t *ps = gs_pixelshader_create(text.array, "face", NULL);
	dstr_free(&text);
	assert_non_null(ps);

	gs_set_render_target(target, NULL);
	clear_to(0);
	gs_ortho(0.0f, (float)SIZE, 0.0f, (float)SIZE, -100.0f, 100.0f);
	gs_set_cull_mode(GS_NEITHER);
	gs_enable_depth_test(false);
	gs_blend_state_push();
	gs_enable_blending(false);
	gs_load_vertexshader(vs);
	gs_load_pixelshader(ps);
	gs_shader_set_texture(gs_shader_get_param_by_name(ps, "image"), cube);
	gs_draw_sprite(NULL, 0, SIZE, SIZE);
	gs_load_pixelshader(NULL);
	gs_load_vertexshader(NULL);
	gs_blend_state_pop();
	gs_set_render_target(NULL, NULL);
	gs_shader_destroy(ps);

	return read_middle(target);
}

/* Each side in turn, with no other target in between. */
static void each_side_of_a_cube_target(void **state)
{
	(void)state;
	need_device();

	gs_texture_t *cube = gs_cubetexture_create(SIZE, GS_RGBA, 1, NULL, GS_RENDER_TARGET);
	assert_non_null(cube);
	gs_texture_t *target = render_target();

	for (int face = 0; face < FACES; face++) {
		gs_set_cube_render_target(cube, face, NULL);
		clear_to(face_colors[face]);
	}
	gs_set_render_target(NULL, NULL);

	uint32_t read[FACES];
	for (int face = 0; face < FACES; face++)
		read[face] = read_face(cube, target, face);

	gs_texture_destroy(target);
	gs_cubetexture_destroy(cube);

	for (int face = 0; face < FACES; face++) {
		print_message("side %d: %06x, drawn %06x\n", face, read[face], face_colors[face]);
		assert_int_equal(read[face], face_colors[face]);
	}
	assert_int_equal(errors_logged, 0);
}

/* A depth buffer cleared to 0 hides everything drawn behind it. Set again
 * without it, after another target, the target must draw. */
static void depth_buffer_goes_with_the_target(void **state)
{
	(void)state;
	need_device();

	gs_texture_t *tex = render_target();
	gs_texture_t *other = render_target();
	gs_zstencil_t *zs = gs_zstencil_create(SIZE, SIZE, GS_Z24_S8);
	assert_non_null(zs);

	gs_set_render_target(tex, zs);
	clear_to(GREEN);
	draw_white(true);
	const uint32_t hidden = read_middle(tex);

	gs_set_render_target(other, NULL);
	clear_to(0);
	gs_set_render_target(tex, NULL);
	clear_to(GREEN);
	draw_white(true);
	gs_set_render_target(NULL, NULL);
	const uint32_t drawn = read_middle(tex);

	gs_zstencil_destroy(zs);
	gs_texture_destroy(other);
	gs_texture_destroy(tex);

	assert_int_equal(hidden, GREEN);
	assert_int_equal(drawn, WHITE);
	assert_int_equal(errors_logged, 0);
}

/* Destroyed while set: the device has no target, and a new one, which the
 * allocator puts at the same address, is drawn to. */
static void destroyed_target_is_not_current(bool cube)
{
	need_device();

	gs_texture_t *target = render_target();
	gs_texture_t *tex = cube ? gs_cubetexture_create(SIZE, GS_RGBA, 1, NULL, GS_RENDER_TARGET) : render_target();
	assert_non_null(tex);
	if (cube)
		gs_set_cube_render_target(tex, 1, NULL);
	else
		gs_set_render_target(tex, NULL);
	clear_to(BLUE);
	const uintptr_t address = (uintptr_t)tex;
	if (cube)
		gs_cubetexture_destroy(tex);
	else
		gs_texture_destroy(tex);
	gs_texture_t *const current = gs_get_render_target();
	/* reads the target's height */
	gs_set_viewport(0, 0, SIZE, SIZE);

	gs_texture_t *again = cube ? gs_cubetexture_create(SIZE, GS_RGBA, 1, NULL, GS_RENDER_TARGET) : render_target();
	assert_non_null(again);
	print_message("the new target has %s address\n", (uintptr_t)again == address ? "the same" : "another");
	if (cube)
		gs_set_cube_render_target(again, 1, NULL);
	else
		gs_set_render_target(again, NULL);
	clear_to(GREEN);
	gs_set_render_target(NULL, NULL);
	const uint32_t color = cube ? read_face(again, target, 1) : read_middle(again);

	if (cube)
		gs_cubetexture_destroy(again);
	else
		gs_texture_destroy(again);
	gs_texture_destroy(target);

	assert_null(current);
	assert_int_equal(color, GREEN);
	assert_int_equal(errors_logged, 0);
}

static void destroyed_2d_target_is_not_current(void **state)
{
	(void)state;
	destroyed_target_is_not_current(false);
}

static void destroyed_cube_target_is_not_current(void **state)
{
	(void)state;
	destroyed_target_is_not_current(true);
}

/* A target destroyed while set with a live depth buffer: GL binds the
 * default framebuffer, so the device has neither, as texture-render.c.h
 * saves and restores them as a pair. The caller's depth buffer still
 * works with a new target. */
static void destroyed_target_drops_its_depth_buffer(void **state)
{
	(void)state;
	need_device();

	gs_texture_t *tex = render_target();
	gs_zstencil_t *zs = gs_zstencil_create(SIZE, SIZE, GS_Z24_S8);
	assert_non_null(zs);
	gs_set_render_target(tex, zs);
	clear_to(GREEN);
	gs_texture_destroy(tex);
	gs_texture_t *const current = gs_get_render_target();
	gs_zstencil_t *const current_zs = gs_get_zstencil_target();

	gs_texture_t *again = render_target();
	gs_set_render_target(again, zs);
	clear_to(GREEN);
	draw_white(true);
	gs_zstencil_t *const rebound = gs_get_zstencil_target();
	gs_set_render_target(NULL, NULL);
	const uint32_t hidden = read_middle(again);

	gs_texture_destroy(again);
	gs_zstencil_destroy(zs);

	assert_null(current);
	assert_null(current_zs);
	assert_ptr_equal(rebound, zs);
	assert_int_equal(hidden, GREEN);
	assert_int_equal(errors_logged, 0);
}

/* Destroyed while set: the device has no depth buffer, and the target draws
 * without one. A new depth buffer at the same address is attached. */
static void destroyed_depth_buffer_is_not_current(void **state)
{
	(void)state;
	need_device();

	gs_texture_t *tex = render_target();
	gs_zstencil_t *zs = gs_zstencil_create(SIZE, SIZE, GS_Z24_S8);
	assert_non_null(zs);
	gs_set_render_target(tex, zs);
	clear_to(GREEN);
	const uintptr_t address = (uintptr_t)zs;
	gs_zstencil_destroy(zs);
	gs_zstencil_t *const current = gs_get_zstencil_target();
	gs_texture_t *const target_kept = gs_get_render_target();

	/* GL takes a deleted buffer off the bound framebuffer itself */
	draw_white(true);
	const uint32_t without = read_middle(tex);

	zs = gs_zstencil_create(SIZE, SIZE, GS_Z24_S8);
	assert_non_null(zs);
	print_message("the new depth buffer has %s address\n", (uintptr_t)zs == address ? "the same" : "another");
	gs_set_render_target(tex, zs);
	clear_to(GREEN);
	draw_white(true);
	gs_set_render_target(NULL, NULL);
	const uint32_t hidden = read_middle(tex);

	gs_zstencil_destroy(zs);
	gs_texture_destroy(tex);

	assert_null(current);
	assert_ptr_equal(target_kept, tex);
	assert_int_equal(without, WHITE);
	assert_int_equal(hidden, GREEN);
	assert_int_equal(errors_logged, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(each_side_of_a_cube_target, begin_test),
		cmocka_unit_test_setup(depth_buffer_goes_with_the_target, begin_test),
		cmocka_unit_test_setup(destroyed_2d_target_is_not_current, begin_test),
		cmocka_unit_test_setup(destroyed_cube_target_is_not_current, begin_test),
		cmocka_unit_test_setup(destroyed_depth_buffer_is_not_current, begin_test),
		cmocka_unit_test_setup(destroyed_target_drops_its_depth_buffer, begin_test),
	};
	return cmocka_run_group_tests(tests, create_device, destroy_device);
}
