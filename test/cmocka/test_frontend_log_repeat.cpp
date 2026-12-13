// The C++ headers go first: cmocka.h defines macros (fail, ...) that clash
// with libstdc++.
#include <cstdlib>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
// The Windows cmocka.h has no extern "C" guard of its own.
extern "C" {
#include <cmocka.h>
}

#include "log-repeat.hpp"

/* obs-rust/obs-studio#6370 (upstream obsproject/obs-studio@fc2bce5e9): the
 * frontend log handler collapses a line repeated more than 30 times. It only
 * noticed a repeat when the format string pointer matched the last one, so
 * the same text logged through different format strings (a string built at
 * run time, or the same message from two modules) was never collapsed. */

static const int limit = LogRepeatFilter::max_repeated_lines;

/* Logs `count` lines through `filter` and returns how many were written. */
static int written(LogRepeatFilter &filter, int count, const char *(*fmt)(int), const char *text)
{
	int kept = 0;
	for (int i = 0; i < count; i++) {
		int repeated = 0;
		if (!filter.Check(fmt(i), text, &repeated)) {
			kept++;
		}
		assert_int_equal(repeated, 0);
	}
	return kept;
}

static const char *same_format(int)
{
	return "%s";
}

/* Two distinct format strings with the same text after formatting. */
static const char fmt_a[] = "Too many repeated entries";
static const char fmt_b[] = "Too many repeated entries";

static const char *alternating_format(int i)
{
	return (i % 2) ? fmt_a : fmt_b;
}

static void same_pointer_repeats_collapse(void **state)
{
	(void)state;
	LogRepeatFilter filter;

	/* The first line plus `limit` repeats are written, the rest dropped. */
	assert_int_equal(written(filter, 100, same_format, "same line"), limit + 1);

	int repeated = 0;
	assert_false(filter.Check("other", "a different line", &repeated));
	assert_int_equal(repeated, 100 - 1 - limit);
}

static void distinct_pointers_same_text_collapse(void **state)
{
	(void)state;
	LogRepeatFilter filter;

	/* Two string literals with the same text must not share storage for this test. */
	assert_ptr_not_equal(static_cast<const void *>(fmt_a), static_cast<const void *>(fmt_b));

	assert_int_equal(written(filter, 100, alternating_format, "Too many repeated entries"), limit + 1);

	int repeated = 0;
	assert_false(filter.Check("other", "a different line", &repeated));
	assert_int_equal(repeated, 100 - 1 - limit);
}

static void distinct_pointers_different_text_are_kept(void **state)
{
	(void)state;
	LogRepeatFilter filter;
	static const char *texts[] = {"first line", "second line, longer"};

	for (int i = 0; i < 100; i++) {
		int repeated = 0;
		assert_false(filter.Check(alternating_format(i), texts[i % 2], &repeated));
		assert_int_equal(repeated, 0);
	}
}

static void short_run_reports_nothing(void **state)
{
	(void)state;
	LogRepeatFilter filter;

	assert_int_equal(written(filter, limit + 1, same_format, "same line"), limit + 1);

	int repeated = 0;
	assert_false(filter.Check("other", "a different line", &repeated));
	assert_int_equal(repeated, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(same_pointer_repeats_collapse),
		cmocka_unit_test(distinct_pointers_same_text_collapse),
		cmocka_unit_test(distinct_pointers_different_text_are_kept),
		cmocka_unit_test(short_run_reports_nothing),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
