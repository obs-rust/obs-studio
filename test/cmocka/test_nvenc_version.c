#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <nvenc-version.h>

#define V12_0 NVENC_VER(12, 0)
#define V12_1 NVENC_VER(12, 1)
#define V12_2 NVENC_VER(12, 2)
#define V13_0 NVENC_VER(13, 0)
#define V13_1 NVENC_VER(13, 1)

/* #4853: drivers 551 to 566 support NVENC 12.2, the build uses 13.0. */
static void test_older_driver_lowers_the_version(void **state)
{
	(void)state;

	assert_int_equal(nvenc_negotiate_version(V13_0, V12_2, V12_2), V12_2);
	assert_int_equal(nvenc_negotiate_version(V13_1, V12_2, V12_2), V12_2);
	assert_int_equal(nvenc_negotiate_version(V13_1, V12_2, V13_0), V13_0);
}

static void test_current_driver_keeps_the_compiled_version(void **state)
{
	(void)state;

	assert_int_equal(nvenc_negotiate_version(V13_0, V12_2, V13_0), V13_0);
	assert_int_equal(nvenc_negotiate_version(V13_0, V12_2, V13_1), V13_0);
	assert_int_equal(nvenc_negotiate_version(V13_0, V12_2, NVENC_VER(14, 0)), V13_0);
}

static void test_too_old_driver_is_refused(void **state)
{
	(void)state;

	assert_int_equal(nvenc_negotiate_version(V13_0, V12_2, V12_1), 0);
	assert_int_equal(nvenc_negotiate_version(V13_0, V12_2, NVENC_VER(11, 1)), 0);
	assert_int_equal(nvenc_negotiate_version(V13_0, V12_2, 0), 0);
}

/* Headers with no older compatible version need a driver at least as new. */
static void test_build_without_a_fallback_needs_its_own_version(void **state)
{
	(void)state;

	assert_int_equal(nvenc_negotiate_version(V12_0, V12_0, V12_0), V12_0);
	assert_int_equal(nvenc_negotiate_version(V12_0, V12_0, V13_0), V12_0);
	assert_int_equal(nvenc_negotiate_version(V12_1, V12_1, V12_0), 0);
}

/* NVENCAPI_VERSION is major | (minor << 24), unlike the driver's answer. */
static void test_api_version_encoding(void **state)
{
	(void)state;

	assert_int_equal(nvenc_api_version(V12_2), 0x0200000c);
	assert_int_equal(nvenc_api_version(V13_0), 0x0000000d);
	assert_int_equal(nvenc_api_version(V13_1), 0x0100000d);
}

static void test_13_0_features_need_13_0(void **state)
{
	(void)state;

	assert_false(nvenc_version_has_13_0(0));
	assert_false(nvenc_version_has_13_0(V12_2));
	assert_true(nvenc_version_has_13_0(V13_0));
	assert_true(nvenc_version_has_13_0(V13_1));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_older_driver_lowers_the_version),
		cmocka_unit_test(test_current_driver_keeps_the_compiled_version),
		cmocka_unit_test(test_too_old_driver_is_refused),
		cmocka_unit_test(test_build_without_a_fallback_needs_its_own_version),
		cmocka_unit_test(test_api_version_encoding),
		cmocka_unit_test(test_13_0_features_need_13_0),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
