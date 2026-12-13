#include <setjmp.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include <graphics/image-file.h>
#include <util/base.h>
#include <util/bmem.h>

/*
 * #6521: gs_image_file_ex_init on a .gif that libnsgif cannot scan (not a
 * GIF, or cut before its first frame) fails with the corruption warning.
 * It used to call nsgif_data_scan again until it returned NSGIF_OK, which on
 * the same data it never does, so the loading thread hung.
 *
 * No graphics context: the failure happens before any texture is made.
 * The fixtures are written by data/image-file.py.
 */

#define DATA(name) IMAGE_FILE_DATA_DIR "/" name

static char log_text[4096];

static void capture_log(int level, const char *format, va_list args, void *param)
{
	size_t used = strlen(log_text);

	(void)level;
	(void)param;
	if (used + 1 >= sizeof(log_text))
		return;
	vsnprintf(log_text + used, sizeof(log_text) - used - 1, format, args);
	strcat(log_text, "\n");
}

static int setup(void **state)
{
	(void)state;
	log_text[0] = 0;
	base_set_log_handler(capture_log, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	base_set_log_handler(NULL, NULL);
	return 0;
}

static bool is_zeroed(const gs_image_file_ex_t *image)
{
	static const gs_image_file_ex_t zero;
	return memcmp(image, &zero, sizeof(zero)) == 0;
}

static void check_unscannable(const char *path)
{
	gs_image_file_ex_t image;
	long allocs = bnum_allocs();
	char expected[1024];

	gs_image_file_ex_init(&image, path, GS_IMAGE_ALPHA_STRAIGHT);
	assert_true(is_zeroed(&image));
	assert_false(image.loaded);
	assert_int_equal(bnum_allocs(), allocs);

	snprintf(expected, sizeof(expected),
		 "init_animated_gif: Failed to initialize gif '%s', possible file corruption", path);
	assert_non_null(strstr(log_text, expected));
	/* FFmpeg is not tried, as for the other GIF failures. */
	assert_null(strstr(log_text, "Failed to load file"));

	gs_image_file_ex_free(&image);
	assert_int_equal(bnum_allocs(), allocs);
}

static void not_a_gif_test(void **state)
{
	(void)state;
	check_unscannable(DATA("image-file-corrupt.gif"));
}

static void truncated_gif_test(void **state)
{
	(void)state;
	check_unscannable(DATA("image-file-truncated.gif"));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(not_a_gif_test, setup, teardown),
		cmocka_unit_test_setup_teardown(truncated_gif_test, setup, teardown),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
