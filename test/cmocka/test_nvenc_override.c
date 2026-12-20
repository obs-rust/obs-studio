#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <nvenc-override.h>

static void test_explicit_off_beats_preset_lookahead(void **state)
{
	(void)state;

	/* The preset would turn lookahead on. The override wrote lookahead=false. */
	assert_false(nvenc_lookahead_enabled(true, true, false));
	assert_true(nvenc_lookahead_force_off(true, false));

	/* No explicit setting: the preset still enables it. */
	assert_true(nvenc_lookahead_enabled(true, false, false));
	assert_false(nvenc_lookahead_force_off(false, false));

	/* Explicit on stays on even when the preset would not. */
	assert_true(nvenc_lookahead_enabled(false, true, true));
	assert_false(nvenc_lookahead_force_off(true, true));

	/* Neither the preset nor the setting asks for it. */
	assert_false(nvenc_lookahead_enabled(false, false, false));
}

static void test_uhq_forces_at_least_four_bframes(void **state)
{
	(void)state;

	assert_int_equal(nvenc_bframes_for_uhq(true, 0), 4);
	assert_int_equal(nvenc_bframes_for_uhq(true, 3), 4);
	assert_int_equal(nvenc_bframes_for_uhq(true, 4), 4);
	assert_int_equal(nvenc_bframes_for_uhq(true, 5), 5);
	assert_int_equal(nvenc_bframes_for_uhq(false, 0), 0);
	assert_int_equal(nvenc_bframes_for_uhq(false, 2), 2);
}

/* #7393: NVENC's MASTERING_DISPLAY_INFO fields are named, so each gets its
 * own P3-D65 primary. Raw SEI slot order (green, blue, red) is what QSV and
 * VideoToolbox arrays take, not this struct. */
static void test_mastering_primaries_go_to_their_named_fields(void **state)
{
	(void)state;

	const struct nvenc_mastering_primaries p = nvenc_mastering_primaries_p3d65();
	assert_int_equal(p.red.x, 34000);   /* 0.680 */
	assert_int_equal(p.red.y, 16000);   /* 0.320 */
	assert_int_equal(p.green.x, 13250); /* 0.265 */
	assert_int_equal(p.green.y, 34500); /* 0.690 */
	assert_int_equal(p.blue.x, 7500);   /* 0.150 */
	assert_int_equal(p.blue.y, 3000);   /* 0.060 */
	assert_int_equal(p.white.x, 15635); /* 0.3127 */
	assert_int_equal(p.white.y, 16450); /* 0.3290 */
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_explicit_off_beats_preset_lookahead),
		cmocka_unit_test(test_uhq_forces_at_least_four_bframes),
		cmocka_unit_test(test_mastering_primaries_go_to_their_named_fields),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
