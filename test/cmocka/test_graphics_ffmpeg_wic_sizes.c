#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include "libobs/graphics/graphics-ffmpeg-host-pq.h"
#include "libobs/graphics/graphics-ffmpeg-host-wic-checks.h"

/*
 * The buffer sizes of the image loader's Windows host
 * (graphics-ffmpeg-host-windows.c, obs-rust/obs-studio#6499).
 *
 * wic_image_init_internal() sized its buffers as (8 * width) * height and
 * (4 * width) * height in 32-bit UINT. A crafted JPEG XR image of
 * 32769 x 16384 wrapped the first to 128 KB while the second was 2 GB: the
 * PQ conversion wrote past the 128 KB buffer, or, bounded, filled it and the
 * image still "loaded" at its full size, so the texture read 4 GB from it.
 * gs_image_wic_sizes() now refuses a size that does not fit, and the PQ
 * conversion stops at the end of its destination.
 *
 * The test includes only the headers: test_graphics_ffmpeg_wic_sizes builds
 * the C files beside it, test_graphics_ffmpeg_wic_sizes_rust links the Rust
 * shims. Neither needs Windows or WIC.
 */

static void expect_refused(uint32_t width, uint32_t height)
{
	uint32_t size = 7, intermediate_size = 9;
	assert_false(gs_image_wic_sizes(width, height, &size, &intermediate_size));
	/* Nothing is stored on a refusal. */
	assert_int_equal(size, 7);
	assert_int_equal(intermediate_size, 9);
}

static void expect_sizes(uint32_t width, uint32_t height, uint32_t want_size, uint32_t want_intermediate)
{
	uint32_t size = 0, intermediate_size = 0;
	assert_true(gs_image_wic_sizes(width, height, &size, &intermediate_size));
	assert_int_equal(size, want_size);
	assert_int_equal(intermediate_size, want_intermediate);
}

/* The report's image: 8 * w * h wraps to 131072 while 4 * w * h is 2 GB. */
static void test_report_image_refused(void **state)
{
	(void)state;
	expect_refused(32769, 16384);
	expect_refused(16384, 32769);
}

/* 8 * w * h is exactly 2^32: it wrapped to 0, then bmalloc(0) crashed. */
static void test_wrap_to_zero_refused(void **state)
{
	(void)state;
	expect_refused(32768, 16384);
	expect_refused(536870912, 1);
	expect_refused(UINT32_MAX, UINT32_MAX);
}

/* No texels: nothing to load. */
static void test_empty_refused(void **state)
{
	(void)state;
	expect_refused(0, 0);
	expect_refused(0, 5);
	expect_refused(5, 0);
}

static void test_sizes_that_fit(void **state)
{
	(void)state;
	expect_sizes(1, 1, 8, 4);
	expect_sizes(1920, 1080, 1920u * 1080u * 8u, 1920u * 1080u * 4u);
	/* The largest single row, and a large image just under 4 GB. */
	expect_sizes(536870911, 1, 4294967288u, 2147483644u);
	expect_sizes(8192, 65535, 4294901760u, 2147450880u);
}

/* The PQ conversion writes only the texels its destination holds: here one
 * texel's 8 bytes for four source texels. Under AddressSanitizer a write
 * past dst fails the test. */
static void test_pq_short_dst(void **state)
{
	(void)state;
	uint32_t src[4] = {0x3ff003ffu, 0, 0x000ffc00u, 0x3ff00000u};
	uint8_t *dst = malloc(8);
	assert_non_null(dst);
	memset(dst, 0xab, 8);

	gs_image_pq10_to_scrgb(dst, 8, (const uint8_t *)src, sizeof(src));

	uint16_t alpha;
	memcpy(&alpha, dst + 6, sizeof(alpha));
	assert_int_equal(alpha, 0x3c00);
	free(dst);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_report_image_refused), cmocka_unit_test(test_wrap_to_zero_refused),
		cmocka_unit_test(test_empty_refused),        cmocka_unit_test(test_sizes_that_fit),
		cmocka_unit_test(test_pq_short_dst),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
