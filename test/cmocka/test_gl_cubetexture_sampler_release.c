/* #6733: the OpenGL backend's gs_cubetexture_destroy() (libobs-opengl
 * gl-texturecube.c.h) must drop the reference the texture holds on its
 * current sampler state, as gs_texture_destroy() does for 2D and 3D
 * textures. Drawing a texture through an effect makes load_texture_sampler()
 * keep the effect's sampler state in tex->cur_sampler and take a reference
 * on it; the cube destroy never released it, so each drawn and destroyed
 * cube texture leaked one sampler state (the nightly asan run found it in
 * test_gl_cubetexture_faces).
 *
 * One cycle creates a cube texture and an effect with a sampler_state, draws
 * once so the texture takes the sampler, and destroys both. The first cycle
 * warms up whatever the device keeps; the second must end with as many
 * bmalloc allocations as the first did. Runs libobs-opengl on whatever GL
 * the display has (Mesa's software GL under xvfb-run in CI) and skips
 * without a display. */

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
#include <util/bmem.h>

#define SIZE 4
#define FACES 6

static const char effect_text[] = "uniform float4x4 ViewProj;\n"
				  "uniform texture_cube image;\n"
				  "\n"
				  "sampler_state point_clamp {\n"
				  "\tFilter   = Point;\n"
				  "\tAddressU = Clamp;\n"
				  "\tAddressV = Clamp;\n"
				  "\tAddressW = Clamp;\n"
				  "};\n"
				  "\n"
				  "struct VertInOut {\n"
				  "\tfloat4 pos : POSITION;\n"
				  "};\n"
				  "\n"
				  "VertInOut VSDefault(VertInOut vert_in)\n"
				  "{\n"
				  "\tVertInOut vert_out;\n"
				  "\tvert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);\n"
				  "\treturn vert_out;\n"
				  "}\n"
				  "\n"
				  "float4 PSFace(VertInOut vert_in) : TARGET\n"
				  "{\n"
				  "\treturn image.Sample(point_clamp, float3(1.0, 0.0, 0.0));\n"
				  "}\n"
				  "\n"
				  "technique Draw\n"
				  "{\n"
				  "\tpass\n"
				  "\t{\n"
				  "\t\tvertex_shader = VSDefault(vert_in);\n"
				  "\t\tpixel_shader  = PSFace(vert_in);\n"
				  "\t}\n"
				  "}\n";

static bool display_set(void)
{
	return getenv("DISPLAY") || getenv("WAYLAND_DISPLAY");
}

/* Creates a cube texture and an effect, draws the cube once through the
 * effect's sampler, and destroys both. Returns bnum_allocs() afterwards. */
static long draw_and_destroy_cube(void)
{
	uint8_t pixels[SIZE * SIZE * 4];
	memset(pixels, 0x80, sizeof(pixels));
	const uint8_t *data[FACES];
	for (int face = 0; face < FACES; face++)
		data[face] = pixels;

	gs_texture_t *cube = gs_cubetexture_create(SIZE, GS_RGBA, 1, data, 0);
	gs_texrender_t *target = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	char *errors = NULL;
	gs_effect_t *effect = gs_effect_create(effect_text, NULL, &errors);
	if (!effect)
		fprintf(stderr, "gs_effect_create failed: %s\n", errors ? errors : "(no errors)");
	bfree(errors);
	assert_non_null(cube);
	assert_non_null(target);
	assert_non_null(effect);

	gs_eparam_t *image = gs_effect_get_param_by_name(effect, "image");
	assert_non_null(image);

	struct vec4 clear_color;
	vec4_zero(&clear_color);
	gs_texrender_reset(target);
	assert_true(gs_texrender_begin(target, SIZE, SIZE));
	gs_ortho(0.0f, (float)SIZE, 0.0f, (float)SIZE, -100.0f, 100.0f);
	gs_matrix_push();
	gs_matrix_identity();
	/* as the core's render loop sets them (no core runs here) */
	gs_set_cull_mode(GS_NEITHER);
	gs_enable_depth_test(false);
	gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);
	gs_effect_set_texture(image, cube);
	while (gs_effect_loop(effect, "Draw"))
		gs_draw_sprite(NULL, 0, SIZE, SIZE);
	gs_matrix_pop();
	gs_texrender_end(target);

	gs_effect_destroy(effect);
	gs_cubetexture_destroy(cube);
	gs_texrender_destroy(target);
	return bnum_allocs();
}

static void cube_destroy_releases_its_sampler(void **state)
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

	long warm = draw_and_destroy_cube();
	long after = draw_and_destroy_cube();

	gs_leave_context();
	gs_destroy(graphics);

	if (after != warm)
		fprintf(stderr, "bmalloc allocations: %ld after the warm-up cycle, %ld after the next\n", warm, after);
	assert_int_equal(after, warm);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(cube_destroy_releases_its_sampler),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
