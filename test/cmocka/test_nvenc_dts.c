#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdbool.h>
#include <stdint.h>
#include <cmocka.h>

#include <nvenc-dts.h>

/* The split-GPU staging ring drops frames before NVENC sees them, so the pts it
 * is given have gaps. DTS must still rise and never pass the packet's pts. */

#define MAX_FRAMES 64

/* pts: accepted frames in display order. order: display index of each packet. */
static void check(const int64_t *pts, const size_t *order, size_t count, int bframes, uint32_t timebase_num,
		  int64_t *dts)
{
	struct deque list = {0};
	int lead = bframes;
	for (size_t i = 0; i < count; i++)
		deque_push_back(&list, &pts[i], sizeof(pts[i]));

	for (size_t i = 0; i < count; i++) {
		dts[i] = nvenc_next_dts(&list, &lead, timebase_num);
		assert_true(dts[i] <= pts[order[i]]);
		if (i)
			assert_true(dts[i] > dts[i - 1]);
	}
	deque_free(&list);
}

/* I0, then each group's P before its B-frames; a last partial group still ends
 * in a P. Reversed B-frames are the deepest reordering a group can have. */
static void decode_order(size_t *order, size_t count, size_t bframes, bool reverse)
{
	size_t n = 0;
	order[n++] = 0;
	for (size_t first = 1; first < count; first += bframes + 1) {
		const size_t p = first + bframes < count ? first + bframes : count - 1;
		order[n++] = p;
		for (size_t i = 0; i < p - first; i++)
			order[n++] = reverse ? p - 1 - i : first + i;
	}
	assert_int_equal(n, count);
}

static void drops_inside_a_reordered_group(void **state)
{
	(void)state;
	/* The ring takes 0-2, drops 3-5 while full, then takes 6: I0 P6 B1 B2 */
	const int64_t pts[] = {0, 1, 2, 6};
	const size_t order[] = {0, 3, 1, 2};
	const int64_t expected[] = {-2, -1, 0, 1};
	int64_t dts[4];
	check(pts, order, 4, 2, 1, dts);
	for (size_t i = 0; i < 4; i++)
		assert_int_equal(dts[i], expected[i]);
}

static void any_drop_position_and_length(void **state)
{
	(void)state;
	for (int bframes = 0; bframes <= 4; bframes++) {
		for (size_t at = 1; at < 16; at++) {
			for (int64_t gap = 1; gap <= 30; gap++) {
				int64_t pts[MAX_FRAMES], dts[MAX_FRAMES];
				size_t order[MAX_FRAMES];
				/* a second drop five frames later */
				for (size_t i = 0; i < MAX_FRAMES; i++)
					pts[i] = 1001 * ((int64_t)i + (i >= at ? gap : 0) + (i >= at + 5 ? gap : 0));
				for (int reverse = 0; reverse < 2; reverse++) {
					decode_order(order, MAX_FRAMES, (size_t)bframes, reverse);
					check(pts, order, MAX_FRAMES, bframes, 1001, dts);
				}
			}
		}
	}
}

static void without_drops_dts_is_pts_less_the_bframes(void **state)
{
	(void)state;
	for (int bframes = 0; bframes <= 4; bframes++) {
		int64_t pts[MAX_FRAMES], dts[MAX_FRAMES];
		size_t order[MAX_FRAMES];
		for (size_t i = 0; i < MAX_FRAMES; i++)
			pts[i] = 1001 * (int64_t)i;
		decode_order(order, MAX_FRAMES, (size_t)bframes, false);
		check(pts, order, MAX_FRAMES, bframes, 1001, dts);
		for (size_t i = 0; i < MAX_FRAMES; i++)
			assert_int_equal(dts[i], pts[i] - 1001 * bframes);
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(drops_inside_a_reordered_group),
		cmocka_unit_test(any_drop_position_and_length),
		cmocka_unit_test(without_drops_dts_is_pts_less_the_bframes),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
