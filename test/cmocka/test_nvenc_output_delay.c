#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <nvenc-override.h>

static void test_output_delay_without_lookahead_is_one_minigop(void **state)
{
	(void)state;

	/* Ring sizes as nvenc.c.h computes them: max(4, P * 4). */
	assert_int_equal(nvenc_output_delay(4, 0, false), 2);  /* intra only */
	assert_int_equal(nvenc_output_delay(4, 1, false), 3);  /* bf=0 */
	assert_int_equal(nvenc_output_delay(12, 3, false), 5); /* bf=2 */
	assert_int_equal(nvenc_output_delay(20, 5, false), 7); /* bf=4 UHQ */

	/* Never more than the ring can hold. */
	assert_int_equal(nvenc_output_delay(4, 5, false), 3);
}

static void test_output_delay_with_lookahead_uses_whole_ring(void **state)
{
	(void)state;

	assert_int_equal(nvenc_output_delay(20, 3, true), 19);
	assert_int_equal(nvenc_output_delay(64, 5, true), 63);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_output_delay_without_lookahead_is_one_minigop),
		cmocka_unit_test(test_output_delay_with_lookahead_uses_whole_ring),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
