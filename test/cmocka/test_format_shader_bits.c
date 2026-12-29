/* Bits that the format conversion shaders lose or add
 * (obs-rust/obs-studio#8311):
 *
 * - R10L, the 10-bit RGB of DeckLink cards: the low 4 bits of green were
 *   always 0, so green had 64 levels instead of 1024.
 * - I010: a color above white went past the 10 bits of a sample.
 * - YA2L, 12 bits with alpha: a fully opaque pixel was not quite opaque.
 *
 * Each case runs a technique of the real format_conversion.effect on a
 * texture with known values, and reads back what it draws. The expected
 * values come from the definition of the format, not from the shader.
 *
 * They need a display, so they run under xvfb-run and skip without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <math.h>
#include <stdio.h>
#include <string.h>

#include <graphics/vec4.h>
#include <obs.h>
#include <util/bmem.h>

#define SIZE 32
#define PIXELS (SIZE * SIZE)

static gs_effect_t *effect;

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video failed: skipping\n");
		return 0;
	}

	char *path = obs_find_data_file("format_conversion.effect");
	obs_enter_graphics();
	effect = gs_effect_create_from_file(path, NULL);
	obs_leave_graphics();
	bfree(path);
	return effect ? 0 : -1;
}

static int teardown(void **state)
{
	(void)state;
	if (effect) {
		obs_enter_graphics();
		gs_effect_destroy(effect);
		obs_leave_graphics();
	}
	if (obs_initialized())
		obs_shutdown();
	return 0;
}

/* Draws the technique over SIZE x SIZE pixels and copies the target. The
 * graphics context is entered, and the parameters are set. */
static void draw(const char *technique, enum gs_color_format format, void *pixels)
{
	const size_t row = SIZE * (size_t)gs_get_format_bpp(format) / 8;
	gs_texrender_t *target = gs_texrender_create(format, GS_ZS_NONE);
	assert_non_null(target);
	assert_non_null(gs_effect_get_technique(effect, technique));
	assert_true(gs_texrender_begin(target, SIZE, SIZE));
	gs_enable_blending(false);
	while (gs_effect_loop(effect, technique))
		gs_draw(GS_TRIS, 0, 3);
	gs_enable_blending(true);
	gs_texrender_end(target);

	gs_stagesurf_t *stage = gs_stagesurface_create(SIZE, SIZE, format);
	gs_stage_texture(stage, gs_texrender_get_texture(target));
	uint8_t *data;
	uint32_t linesize;
	assert_true(gs_stagesurface_map(stage, &data, &linesize));
	for (size_t y = 0; y < SIZE; y++)
		memcpy((uint8_t *)pixels + y * row, data + y * linesize, row);
	gs_stagesurface_unmap(stage);
	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(target);
}

static gs_texture_t *set_image(const char *name, enum gs_color_format format, const void *pixels)
{
	const uint8_t *data = pixels;
	gs_texture_t *texture = gs_texture_create(SIZE, SIZE, format, 1, &data, 0);
	assert_non_null(texture);
	gs_effect_set_texture(gs_effect_get_param_by_name(effect, name), texture);
	return texture;
}

static void set_vec4(const char *name, float x, float y, float z, float w)
{
	struct vec4 value;
	vec4_set(&value, x, y, z, w);
	gs_effect_set_vec4(gs_effect_get_param_by_name(effect, name), &value);
}

static float srgb_to_linear(float u)
{
	return u <= 0.04045f ? u / 12.92f : powf((u + 0.055f) / 1.055f, 2.4f);
}

static float linear_to_srgb(float u)
{
	return u <= 0.0031308f ? 12.92f * u : 1.055f * powf(u, 1.0f / 2.4f) - 0.055f;
}

/* bmdFormat10BitRGBXLE: a little-endian 32-bit word, red in bits 22 to 31,
 * green in 12 to 21 and blue in 2 to 11. */
static void r10l_keeps_all_bits(void **state)
{
	(void)state;
	if (!effect)
		skip();

	static uint32_t image[PIXELS];
	static float drawn[PIXELS][4];
	for (uint32_t i = 0; i < PIXELS; i++) {
		const uint32_t red = i, green = (i * 7 + 5) % 1024, blue = 1023 - i;
		image[i] = red << 22 | green << 12 | blue << 2;
	}

	obs_enter_graphics();
	gs_texture_t *texture = set_image("image", GS_BGRA_UNORM, image);
	draw("R10L_SRGB_Full_Reverse", GS_RGBA32F, drawn);
	gs_texture_destroy(texture);
	obs_leave_graphics();

	for (uint32_t i = 0; i < PIXELS; i++) {
		const uint32_t want[3] = {i, (i * 7 + 5) % 1024, 1023 - i};
		for (int c = 0; c < 3; c++) {
			const long got = lroundf(linear_to_srgb(drawn[i][c]) * 1023.0f);
			if (got != (long)want[c])
				fprintf(stderr, "pixel %u, %s: %ld, not %u\n", i, &"red\0  green\0blue"[c * 6], got,
					want[c]);
			assert_int_equal(got, want[c]);
		}
	}
}

/* Each plane of I010 has 10 bits in 16. */
static void i010_stays_in_10_bits(void **state)
{
	(void)state;
	if (!effect)
		skip();

	/* the same gray everywhere: black, middle gray, white, and above */
	static const float grays[] = {0.0f, 0.5f, 1.0f, 1.2f, 1.5f, 4.0f};
	for (size_t g = 0; g < sizeof(grays) / sizeof(grays[0]); g++) {
		static float image[PIXELS][4];
		static uint16_t drawn[PIXELS];
		for (size_t i = 0; i < PIXELS; i++) {
			for (int c = 0; c < 3; c++)
				image[i][c] = srgb_to_linear(grays[g]);
			image[i][3] = 1.0f;
		}

		obs_enter_graphics();
		gs_texture_t *texture = set_image("image", GS_RGBA32F, image);
		set_vec4("color_vec0", 0.2126f, 0.7152f, 0.0722f, 0.0f);
		draw("I010_SRGB_Y", GS_R16, drawn);
		gs_texture_destroy(texture);
		obs_leave_graphics();

		const float code = fminf(grays[g], 1.0f) * 1023.0f;
		if (fabsf((float)drawn[0] - code) > 1.0f)
			fprintf(stderr, "gray %.1f: %u, not %.0f\n", grays[g], drawn[0], code);
		assert_true(drawn[0] <= 1023);
		assert_true(fabsf((float)drawn[0] - code) <= 1.0f);
	}
}

/* 12 bits in 16: 4095 is the largest value, for alpha too. */
static void ya2l_alpha_has_its_full_range(void **state)
{
	(void)state;
	if (!effect)
		skip();

	static uint16_t zero[PIXELS], alpha[PIXELS];
	static float drawn[PIXELS][4];
	for (uint32_t i = 0; i < PIXELS; i++)
		alpha[i] = (uint16_t)(i * 4095 / (PIXELS - 1));

	obs_enter_graphics();
	gs_texture_t *textures[] = {
		set_image("image", GS_R16, zero),
		set_image("image1", GS_R16, zero),
		set_image("image2", GS_R16, zero),
		set_image("image3", GS_R16, alpha),
	};
	draw("YA2L_Reverse", GS_RGBA32F, drawn);
	for (size_t i = 0; i < 4; i++)
		gs_texture_destroy(textures[i]);
	obs_leave_graphics();

	for (uint32_t i = 0; i < PIXELS; i++) {
		const float want = (float)alpha[i] / 4095.0f;
		if (fabsf(drawn[i][3] - want) > 0.00002f)
			fprintf(stderr, "alpha %u: %.6f, not %.6f\n", alpha[i], (double)drawn[i][3], (double)want);
		assert_true(fabsf(drawn[i][3] - want) <= 0.00002f);
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(r10l_keeps_all_bits),
		cmocka_unit_test(i010_stays_in_10_bits),
		cmocka_unit_test(ya2l_alpha_has_its_full_range),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
