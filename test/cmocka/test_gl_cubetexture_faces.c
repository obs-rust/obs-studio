/* #6498, part 2: the OpenGL backend's cube upload (libobs-opengl
 * gl-texturecube.c.h, upload_texture_cube()) must give each face its own
 * image. Three faults kept it from that:
 * - it bound each face target (GL_TEXTURE_CUBE_MAP_POSITIVE_X + i) with
 *   glBindTexture, which is GL_INVALID_ENUM, so no face got its data and the
 *   cube sampled as black;
 * - gl_init_face() already leaves the data pointer at the next face, but the
 *   loop advanced it once more, so face t read entry t * (levels + 1): faces
 *   1-4 got the wrong images and face 5 read past the end of a correctly
 *   sized array (entries 6, 8 and 10 of six for one level);
 * - it set GL_TEXTURE_MAX_LEVEL to the level count instead of the last
 *   level, so with a mipmapped min filter a one-level cube was incomplete.
 *
 * Each face of a 4x4 one-level cube gets its own colour. The data array has
 * the six faces followed by five decoy entries, so the old walk reads the
 * decoy colour instead of wild pointers. Each face is drawn into a 4x4
 * target by sampling the cube along that face's axis and read back through a
 * stage surface. Runs libobs-opengl on whatever GL the display has (Mesa's
 * software GL under xvfb-run in CI) and skips without a display. */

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
#define DECOYS 5

static const char effect_text[] = "uniform float4x4 ViewProj;\n"
				  "uniform texture_cube image;\n"
				  "uniform float4 dir;\n"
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
				  "\treturn image.Sample(point_clamp, dir.xyz);\n"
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

/* GL_TEXTURE_CUBE_MAP_POSITIVE_X + i: +X, -X, +Y, -Y, +Z, -Z. */
static const float axes[FACES][3] = {{1, 0, 0}, {-1, 0, 0}, {0, 1, 0}, {0, -1, 0}, {0, 0, 1}, {0, 0, -1}};

static void face_color(int face, uint8_t rgba[4])
{
	rgba[0] = (uint8_t)(20 + face * 40);
	rgba[1] = (uint8_t)(250 - face * 35);
	rgba[2] = (uint8_t)(10 + face * 25);
	rgba[3] = 255;
}

static bool display_set(void)
{
	return getenv("DISPLAY") || getenv("WAYLAND_DISPLAY");
}

static bool close_to(uint8_t a, uint8_t b)
{
	return a > b ? a - b <= 1 : b - a <= 1;
}

static void cube_faces_get_their_own_data(void **state)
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

	uint8_t pixels[FACES + 1][SIZE * SIZE * 4];
	const uint8_t *data[FACES + DECOYS];
	for (int face = 0; face <= FACES; face++) {
		uint8_t rgba[4] = {0xee, 0x11, 0xee, 0xff};
		if (face < FACES)
			face_color(face, rgba);
		for (int i = 0; i < SIZE * SIZE; i++)
			memcpy(&pixels[face][i * 4], rgba, 4);
	}
	for (int i = 0; i < FACES + DECOYS; i++)
		data[i] = i < FACES ? pixels[i] : pixels[FACES];

	gs_texture_t *cube = gs_cubetexture_create(SIZE, GS_RGBA, 1, data, 0);
	gs_texrender_t *target = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	gs_stagesurf_t *stage = gs_stagesurface_create(SIZE, SIZE, GS_RGBA);
	char *errors = NULL;
	gs_effect_t *effect = gs_effect_create(effect_text, NULL, &errors);
	if (!effect)
		fprintf(stderr, "gs_effect_create failed: %s\n", errors ? errors : "(no errors)");
	bfree(errors);
	assert_non_null(cube);
	assert_non_null(target);
	assert_non_null(stage);
	assert_non_null(effect);

	gs_eparam_t *image = gs_effect_get_param_by_name(effect, "image");
	gs_eparam_t *dir = gs_effect_get_param_by_name(effect, "dir");
	assert_non_null(image);
	assert_non_null(dir);

	int wrong = 0;
	for (int face = 0; face < FACES; face++) {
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

		struct vec4 axis;
		vec4_set(&axis, axes[face][0], axes[face][1], axes[face][2], 0.0f);
		gs_effect_set_texture(image, cube);
		gs_effect_set_vec4(dir, &axis);
		gs_blend_state_push();
		gs_enable_blending(false);
		while (gs_effect_loop(effect, "Draw"))
			gs_draw_sprite(NULL, 0, SIZE, SIZE);
		gs_blend_state_pop();
		gs_matrix_pop();
		gs_texrender_end(target);

		gs_stage_texture(stage, gs_texrender_get_texture(target));
		uint8_t *mapped;
		uint32_t linesize;
		assert_true(gs_stagesurface_map(stage, &mapped, &linesize));
		uint8_t want[4];
		face_color(face, want);
		const uint8_t *got = mapped + (size_t)(SIZE / 2) * linesize + (SIZE / 2) * 4;
		bool same = true;
		for (int c = 0; c < 4; c++)
			same &= close_to(got[c], want[c]);
		if (!same) {
			fprintf(stderr, "face %d: read %u %u %u %u, expected %u %u %u %u\n", face, got[0], got[1],
				got[2], got[3], want[0], want[1], want[2], want[3]);
			wrong++;
		}
		gs_stagesurface_unmap(stage);
	}

	gs_effect_destroy(effect);
	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(target);
	gs_cubetexture_destroy(cube);
	gs_leave_context();
	gs_destroy(graphics);

	assert_int_equal(wrong, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(cube_faces_get_their_own_data),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
