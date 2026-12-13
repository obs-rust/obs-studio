#include <setjmp.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <graphics/graphics-internal.h>
#include <util/base.h>
#include <util/bmem.h>

/*
 * #6498: a cube texture whose size is not a power of two, asked for several
 * mip levels (or 0, the full chain), is cut to 1 level, but its initial data
 * is laid out for the levels the caller asked for. The backends read a cube's
 * data face by face, each face with all its levels (D3D11 indexes
 * levels * face + level, OpenGL walks it the same way), so after the cut
 * faces 1-5 would read the caller's smaller mip buffers of face 0 as full
 * faces: a heap over-read. The cube creator must drop the data whenever the
 * cut changed the levels, as it already does for a render target. A cube
 * asked for 1 level (GS_BUILD_MIPMAPS only) keeps one entry per face and its
 * data.
 *
 * No GPU: the fixture of test_texture_create_mip_data, a hand-built
 * graphics_t whose fake device records what the creator passes on, called
 * through libobs's exported symbols (C build, C reference and hybrid).
 */

static char device_token;
static char texture_token;
static const uint8_t pixels[4][4];
static const uint8_t *data[4] = {pixels[0], pixels[1], pixels[2], pixels[3]};

#define LOG_SIZE 1024

static char call_log[LOG_SIZE];
static char warnings[LOG_SIZE];

/* printf-checked, so clang's -Wformat-nonliteral accepts the vsnprintf. */
#if defined(__GNUC__) || defined(__clang__)
#define RECORD_FORMAT __attribute__((format(printf, 2, 3)))
#else
#define RECORD_FORMAT
#endif

RECORD_FORMAT static void append(char *buf, const char *format, ...)
{
	size_t len = strlen(buf);
	va_list args;

	if (len)
		buf[len++] = ';';

	va_start(args, format);
	vsnprintf(buf + len, LOG_SIZE - len, format, args);
	va_end(args);
}

static const char *data_name(const uint8_t **p)
{
	if (!p)
		return "null";
	if (p == data)
		return "data";
	return "?";
}

static void capture_log(int level, const char *format, va_list args, void *param)
{
	char line[256];

	(void)param;
	vsnprintf(line, sizeof(line), format, args);
	if (level == LOG_WARNING)
		append(warnings, "%s", strstr(line, "render targets") ? "render target" : "not pow2");
}

static gs_texture_t *fake_texture_create(gs_device_t *device, uint32_t width, uint32_t height,
					 enum gs_color_format color_format, uint32_t levels, const uint8_t **p,
					 uint32_t flags)
{
	assert_ptr_equal(device, &device_token);
	append(call_log, "tex %ux%u f%d l%u %s 0x%x", width, height, (int)color_format, levels, data_name(p), flags);
	return (gs_texture_t *)&texture_token;
}

static gs_texture_t *fake_cubetexture_create(gs_device_t *device, uint32_t size, enum gs_color_format color_format,
					     uint32_t levels, const uint8_t **p, uint32_t flags)
{
	assert_ptr_equal(device, &device_token);
	append(call_log, "cube %u f%d l%u %s 0x%x", size, (int)color_format, levels, data_name(p), flags);
	return (gs_texture_t *)&texture_token;
}

static void fake_enter_context(gs_device_t *device)
{
	assert_ptr_equal(device, &device_token);
}

static void fake_leave_context(gs_device_t *device)
{
	assert_ptr_equal(device, &device_token);
}

static graphics_t *graphics;

static int setup(void **state)
{
	(void)state;

	graphics = bzalloc(sizeof(struct graphics_subsystem));
	pthread_mutex_init(&graphics->mutex, NULL);
	pthread_mutex_init(&graphics->effect_mutex, NULL);

	graphics->device = (gs_device_t *)&device_token;
	graphics->exports.device_enter_context = fake_enter_context;
	graphics->exports.device_leave_context = fake_leave_context;
	graphics->exports.device_texture_create = fake_texture_create;
	graphics->exports.device_cubetexture_create = fake_cubetexture_create;

	call_log[0] = 0;
	warnings[0] = 0;
	base_set_log_handler(capture_log, NULL);
	gs_enter_context(graphics);
	return 0;
}

static int teardown(void **state)
{
	(void)state;

	gs_leave_context();
	base_set_log_handler(NULL, NULL);
	pthread_mutex_destroy(&graphics->mutex);
	pthread_mutex_destroy(&graphics->effect_mutex);
	bfree(graphics);
	graphics = NULL;
	return 0;
}

static void clear_logs(void)
{
	call_log[0] = 0;
	warnings[0] = 0;
}

/* Several levels asked for: cut to 1, so the data goes. */
static void npot_cube_with_levels_drops_data_test(void **state)
{
	(void)state;

	assert_ptr_equal(gs_cubetexture_create(100, GS_RGBA, 7, data, 0), &texture_token);
	assert_string_equal(call_log, "cube 100 f3 l1 null 0x0");
	assert_string_equal(warnings, "not pow2");

	clear_logs();
	gs_cubetexture_create(100, GS_RGBA, 7, data, GS_BUILD_MIPMAPS | GS_DYNAMIC);
	assert_string_equal(call_log, "cube 100 f3 l1 null 0x2");
	assert_string_equal(warnings, "not pow2");
}

/* Levels 0 (the full chain) is cut the same way. */
static void npot_cube_full_chain_drops_data_test(void **state)
{
	(void)state;

	gs_cubetexture_create(100, GS_RGBA, 0, data, 0);
	assert_string_equal(call_log, "cube 100 f3 l1 null 0x0");
	assert_string_equal(warnings, "not pow2");
}

/* 1 level with GS_BUILD_MIPMAPS: the levels stay as asked, one entry per
 * face, so the data stays (1x1 counts as not a power of two). */
static void npot_cube_one_level_keeps_data_test(void **state)
{
	(void)state;

	gs_cubetexture_create(100, GS_RGBA, 1, data, GS_BUILD_MIPMAPS);
	gs_cubetexture_create(1, GS_RGBA, 1, data, GS_BUILD_MIPMAPS);
	assert_string_equal(call_log, "cube 100 f3 l1 data 0x0;"
				      "cube 1 f3 l1 data 0x0");
	assert_string_equal(warnings, "not pow2;not pow2");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(npot_cube_with_levels_drops_data_test, setup, teardown),
		cmocka_unit_test_setup_teardown(npot_cube_full_chain_drops_data_test, setup, teardown),
		cmocka_unit_test_setup_teardown(npot_cube_one_level_keeps_data_test, setup, teardown),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
