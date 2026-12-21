/* Block-compressed textures (GS_DXT1, GS_DXT3, GS_DXT5) on the OpenGL
 * backend (libobs-opengl gl-texture2d.c.h), upstream obs-studio issue 14343:
 * - gs_texture_map() reported the pitch of one row of pixels
 *   (width * bpp / 8, rounded up to 4 bytes) instead of the pitch of one row
 *   of 4x4 blocks, so a caller writing block rows at that pitch overlapped
 *   them;
 * - gs_texture_unmap() updated the texture with glTexSubImage2D, which is
 *   GL_INVALID_OPERATION on compressed storage, so a dynamic compressed
 *   texture never received its data;
 * - the image and pixel buffer sizes were width * height * bpp / 8, which is
 *   too small when a side is not a multiple of 4, so a 6x6 texture could not
 *   be created with data.
 *
 * Each case fills every 4x4 block with its own solid colour, through
 * gs_texture_map()/gs_texture_unmap() for a dynamic texture or as the
 * creation data otherwise. The texture is then drawn into an RGBA target of
 * the same size, read back through a stage surface, and each block's centre
 * must hold its colour. Runs libobs-opengl on whatever GL the display has
 * (Mesa's software GL under xvfb-run in CI) and skips without a display. */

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

static const char effect_text[] = "uniform float4x4 ViewProj;\n"
				  "uniform texture2d image;\n"
				  "\n"
				  "sampler_state point_clamp {\n"
				  "\tFilter   = Point;\n"
				  "\tAddressU = Clamp;\n"
				  "\tAddressV = Clamp;\n"
				  "};\n"
				  "\n"
				  "struct VertInOut {\n"
				  "\tfloat4 pos : POSITION;\n"
				  "\tfloat2 uv  : TEXCOORD0;\n"
				  "};\n"
				  "\n"
				  "VertInOut VSDefault(VertInOut vert_in)\n"
				  "{\n"
				  "\tVertInOut vert_out;\n"
				  "\tvert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);\n"
				  "\tvert_out.uv  = vert_in.uv;\n"
				  "\treturn vert_out;\n"
				  "}\n"
				  "\n"
				  "float4 PSDraw(VertInOut vert_in) : TARGET\n"
				  "{\n"
				  "\treturn image.Sample(point_clamp, vert_in.uv);\n"
				  "}\n"
				  "\n"
				  "technique Draw\n"
				  "{\n"
				  "\tpass\n"
				  "\t{\n"
				  "\t\tvertex_shader = VSDefault(vert_in);\n"
				  "\t\tpixel_shader  = PSDraw(vert_in);\n"
				  "\t}\n"
				  "}\n";

static bool display_set(void)
{
	return getenv("DISPLAY") || getenv("WAYLAND_DISPLAY");
}

static uint32_t blocks(uint32_t pixels)
{
	return (pixels + 3) / 4;
}

static uint32_t block_bytes(enum gs_color_format format)
{
	return format == GS_DXT1 ? 8 : 16;
}

/* An RGB565 colour per block; expanded to 8 bits the way the decoders do. */
static uint16_t block_565(uint32_t bx, uint32_t by)
{
	uint16_t r = (uint16_t)((3 + bx * 9) & 31);
	uint16_t g = (uint16_t)((60 - by * 17 - bx * 5) & 63);
	uint16_t b = (uint16_t)((7 + by * 11 + bx * 3) & 31);
	return (uint16_t)((r << 11) | (g << 5) | b);
}

static void expand_565(uint16_t c, uint8_t rgb[3])
{
	uint8_t r = (uint8_t)(c >> 11), g = (uint8_t)((c >> 5) & 63), b = (uint8_t)(c & 31);
	rgb[0] = (uint8_t)((r << 3) | (r >> 2));
	rgb[1] = (uint8_t)((g << 2) | (g >> 4));
	rgb[2] = (uint8_t)((b << 3) | (b >> 2));
}

/* One solid block: both endpoints the colour, every index 0, alpha 255. */
static void write_block(uint8_t *dst, enum gs_color_format format, uint16_t c)
{
	if (format == GS_DXT3) {
		memset(dst, 0xff, 8);
		dst += 8;
	} else if (format == GS_DXT5) {
		dst[0] = 255;
		dst[1] = 255;
		memset(dst + 2, 0, 6);
		dst += 8;
	}
	dst[0] = (uint8_t)(c & 0xff);
	dst[1] = (uint8_t)(c >> 8);
	dst[2] = (uint8_t)(c & 0xff);
	dst[3] = (uint8_t)(c >> 8);
	memset(dst + 4, 0, 4);
}

static void fill(uint8_t *dst, uint32_t pitch, enum gs_color_format format, uint32_t width, uint32_t height)
{
	for (uint32_t by = 0; by < blocks(height); by++)
		for (uint32_t bx = 0; bx < blocks(width); bx++)
			write_block(dst + (size_t)by * pitch + (size_t)bx * block_bytes(format), format,
				    block_565(bx, by));
}

static bool close_to(uint8_t a, uint8_t b)
{
	return a > b ? a - b <= 2 : b - a <= 2;
}

struct gl {
	graphics_t *graphics;
	gs_effect_t *effect;
	gs_eparam_t *image;
};

static void gl_up(struct gl *gl)
{
	gl->graphics = NULL;
	if (gs_create(&gl->graphics, GRAPHICS_MODULE_PATH, 0) != GS_SUCCESS) {
		if (display_set()) {
			fprintf(stderr, "gs_create failed with a display set\n");
			fail();
		}
		skip();
	}
	gs_enter_context(gl->graphics);

	char *errors = NULL;
	gl->effect = gs_effect_create(effect_text, NULL, &errors);
	if (!gl->effect)
		fprintf(stderr, "gs_effect_create failed: %s\n", errors ? errors : "(no errors)");
	bfree(errors);
	assert_non_null(gl->effect);
	gl->image = gs_effect_get_param_by_name(gl->effect, "image");
	assert_non_null(gl->image);
}

static void gl_down(struct gl *gl)
{
	gs_effect_destroy(gl->effect);
	gs_leave_context();
	gs_destroy(gl->graphics);
}

/* Draws tex into a width x height RGBA target and counts the blocks whose
 * centre does not hold the block's colour. */
static int wrong_blocks(struct gl *gl, gs_texture_t *tex, uint32_t width, uint32_t height, const char *label)
{
	gs_texrender_t *target = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	gs_stagesurf_t *stage = gs_stagesurface_create(width, height, GS_RGBA);
	assert_non_null(target);
	assert_non_null(stage);

	struct vec4 clear_color;
	vec4_zero(&clear_color);
	assert_true(gs_texrender_begin(target, width, height));
	gs_ortho(0.0f, (float)width, 0.0f, (float)height, -100.0f, 100.0f);
	gs_matrix_push();
	gs_matrix_identity();
	gs_set_cull_mode(GS_NEITHER);
	gs_enable_depth_test(false);
	gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);
	gs_effect_set_texture(gl->image, tex);
	gs_blend_state_push();
	gs_enable_blending(false);
	while (gs_effect_loop(gl->effect, "Draw"))
		gs_draw_sprite(tex, 0, width, height);
	gs_blend_state_pop();
	gs_matrix_pop();
	gs_texrender_end(target);

	gs_stage_texture(stage, gs_texrender_get_texture(target));
	uint8_t *mapped;
	uint32_t linesize;
	assert_true(gs_stagesurface_map(stage, &mapped, &linesize));
	int wrong = 0;
	for (uint32_t by = 0; by < blocks(height); by++) {
		for (uint32_t bx = 0; bx < blocks(width); bx++) {
			uint32_t x = bx * 4 + 1, y = by * 4 + 1;
			const uint8_t *got = mapped + (size_t)y * linesize + (size_t)x * 4;
			uint8_t want[3];
			expand_565(block_565(bx, by), want);
			if (close_to(got[0], want[0]) && close_to(got[1], want[1]) && close_to(got[2], want[2]) &&
			    got[3] == 255)
				continue;
			fprintf(stderr, "%s: block (%u, %u) reads %u %u %u %u, expected %u %u %u 255\n", label, bx, by,
				got[0], got[1], got[2], got[3], want[0], want[1], want[2]);
			wrong++;
		}
	}
	gs_stagesurface_unmap(stage);
	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(target);
	return wrong;
}

static void dynamic_case(enum gs_color_format format, uint32_t width, uint32_t height, const char *label)
{
	struct gl gl;
	gl_up(&gl);

	gs_texture_t *tex = gs_texture_create(width, height, format, 1, NULL, GS_DYNAMIC);
	assert_non_null(tex);

	const uint32_t pitch = blocks(width) * block_bytes(format);
	uint8_t *ptr = NULL;
	uint32_t linesize = 0;
	assert_true(gs_texture_map(tex, &ptr, &linesize));
	if (linesize != pitch)
		fprintf(stderr, "%s: map linesize %u, expected the block-row pitch %u\n", label, linesize, pitch);
	const uint32_t map_linesize = linesize;
	/* Write at the block-row pitch only if the map reported it: a pitch
	 * smaller than a block row would write past the mapped buffer. */
	if (map_linesize == pitch)
		fill(ptr, pitch, format, width, height);
	gs_texture_unmap(tex);

	int wrong = wrong_blocks(&gl, tex, width, height, label);
	gs_texture_destroy(tex);
	gl_down(&gl);

	assert_int_equal(map_linesize, pitch);
	assert_int_equal(wrong, 0);
}

static void static_case(enum gs_color_format format, uint32_t width, uint32_t height, const char *label)
{
	struct gl gl;
	gl_up(&gl);

	const uint32_t pitch = blocks(width) * block_bytes(format);
	uint8_t *data = bzalloc((size_t)pitch * blocks(height));
	fill(data, pitch, format, width, height);
	const uint8_t *levels[1] = {data};
	gs_texture_t *tex = gs_texture_create(width, height, format, 1, levels, 0);
	bfree(data);
	assert_non_null(tex);

	int wrong = wrong_blocks(&gl, tex, width, height, label);
	gs_texture_destroy(tex);
	gl_down(&gl);

	assert_int_equal(wrong, 0);
}

static void dynamic_dxt1_maps_and_uploads_block_rows(void **state)
{
	(void)state;
	dynamic_case(GS_DXT1, 12, 8, "dynamic DXT1 12x8");
}

static void dynamic_dxt3_maps_and_uploads_block_rows(void **state)
{
	(void)state;
	dynamic_case(GS_DXT3, 12, 8, "dynamic DXT3 12x8");
}

static void dynamic_dxt5_maps_and_uploads_block_rows(void **state)
{
	(void)state;
	dynamic_case(GS_DXT5, 12, 8, "dynamic DXT5 12x8");
}

static void dynamic_dxt1_partial_blocks(void **state)
{
	(void)state;
	dynamic_case(GS_DXT1, 6, 6, "dynamic DXT1 6x6");
}

static void static_dxt1_with_data(void **state)
{
	(void)state;
	static_case(GS_DXT1, 12, 8, "static DXT1 12x8");
}

static void static_dxt5_partial_blocks(void **state)
{
	(void)state;
	static_case(GS_DXT5, 6, 6, "static DXT5 6x6");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(dynamic_dxt1_maps_and_uploads_block_rows),
		cmocka_unit_test(dynamic_dxt3_maps_and_uploads_block_rows),
		cmocka_unit_test(dynamic_dxt5_maps_and_uploads_block_rows),
		cmocka_unit_test(dynamic_dxt1_partial_blocks),
		cmocka_unit_test(static_dxt1_with_data),
		cmocka_unit_test(static_dxt5_partial_blocks),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
