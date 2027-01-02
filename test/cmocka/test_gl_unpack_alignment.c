/* The rows of the data given to gs_texture_create() follow each other without
 * padding, as Direct3D 11 takes them. OpenGL expects each row to start at a
 * multiple of 4 bytes unless it is told otherwise, so a texture with 1 or 2
 * bytes per pixel was skewed at most odd widths, and GL read past the end of
 * the data (obs-rust/obs-studio#8314).
 *
 * The buffer of gs_texture_map() does have padded rows, and says so in its
 * linesize. It must still work after an upload of the other kind.
 *
 * Runs on whatever GL the display has (Mesa's software GL under xvfb-run in
 * CI) and skips without a display. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/bmem.h>

#define HEIGHT 6

static bool obs_up;

static const struct {
	const char *name;
	enum gs_color_format format;
	size_t bytes;
} formats[] = {
	{"R8", GS_R8, 1},   {"A8", GS_A8, 1},     {"R8G8", GS_R8G8, 2},
	{"R16", GS_R16, 2}, {"RGBA", GS_RGBA, 4}, {"RGBA16", GS_RGBA16, 8},
};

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
	obs_up = true;
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_initialized())
		obs_shutdown();
	return 0;
}

/* A different value in each byte of the texture, never 0. */
static uint8_t sample(size_t row, size_t y, size_t x)
{
	return (uint8_t)(1 + (y * row + x) * 3 % 255);
}

static int wrong_rows(gs_texture_t *texture, uint32_t width, enum gs_color_format format, size_t row)
{
	int wrong = 0;
	uint8_t *data;
	uint32_t linesize;
	gs_stagesurf_t *stage = gs_stagesurface_create(width, HEIGHT, format);
	assert_non_null(stage);
	gs_stage_texture(stage, texture);
	assert_true(gs_stagesurface_map(stage, &data, &linesize));
	for (size_t y = 0; y < HEIGHT; y++) {
		bool same = true;
		for (size_t x = 0; x < row; x++)
			same = same && data[y * linesize + x] == sample(row, y, x);
		wrong += !same;
	}
	gs_stagesurface_unmap(stage);
	gs_stagesurface_destroy(stage);
	return wrong;
}

static void rows_without_padding(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	int wrong = 0;
	obs_enter_graphics();
	for (size_t f = 0; f < sizeof(formats) / sizeof(formats[0]); f++) {
		for (uint32_t width = 1; width <= 9; width++) {
			/* exactly as large as the image */
			const size_t row = width * formats[f].bytes;
			uint8_t *image = bmalloc(row * HEIGHT);
			for (size_t i = 0; i < row * HEIGHT; i++)
				image[i] = sample(row, 0, i);

			const uint8_t *data = image;
			gs_texture_t *texture = gs_texture_create(width, HEIGHT, formats[f].format, 1, &data, 0);
			assert_non_null(texture);
			const int rows = wrong_rows(texture, width, formats[f].format, row);
			if (rows)
				fprintf(stderr, "%s, width %u: %d of %d rows wrong\n", formats[f].name, width, rows,
					HEIGHT);
			wrong += rows;
			gs_texture_destroy(texture);
			bfree(image);
		}
	}
	obs_leave_graphics();
	assert_int_equal(wrong, 0);
}

static void mapped_rows_with_padding(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	int wrong = 0;
	obs_enter_graphics();
	for (size_t f = 0; f < sizeof(formats) / sizeof(formats[0]); f++) {
		for (uint32_t width = 1; width <= 9; width++) {
			const size_t row = width * formats[f].bytes;
			uint8_t *image = bzalloc(row * HEIGHT);
			const uint8_t *data = image;
			gs_texture_t *texture =
				gs_texture_create(width, HEIGHT, formats[f].format, 1, &data, GS_DYNAMIC);
			assert_non_null(texture);
			bfree(image);

			uint8_t *mapped;
			uint32_t linesize;
			assert_true(gs_texture_map(texture, &mapped, &linesize));
			assert_true(linesize >= row);
			for (size_t y = 0; y < HEIGHT; y++) {
				for (size_t x = 0; x < row; x++)
					mapped[y * linesize + x] = sample(row, y, x);
			}
			gs_texture_unmap(texture);
			wrong += wrong_rows(texture, width, formats[f].format, row);
			gs_texture_destroy(texture);
		}
	}
	obs_leave_graphics();
	assert_int_equal(wrong, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(rows_without_padding),
		cmocka_unit_test(mapped_rows_with_padding),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
