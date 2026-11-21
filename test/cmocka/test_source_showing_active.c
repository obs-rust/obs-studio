/* Characterize the extracted C and the linked public API without starting OBS. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define obs_source_active characterized_source_active
#define obs_source_showing characterized_source_showing
#include "libobs/obs-source-showing-active.c.h"
#undef obs_source_showing
#undef obs_source_active

struct query_pair {
	bool (*active)(const obs_source_t *);
	bool (*showing)(const obs_source_t *);
};

static const struct query_pair queries[] = {
	{characterized_source_active, characterized_source_showing},
	{obs_source_active, obs_source_showing},
};

struct log_capture {
	unsigned count;
	int level;
	char message[128];
};

#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	struct log_capture *capture = param;
	capture->count++;
	capture->level = level;
	vsnprintf(capture->message, sizeof(capture->message), format, args);
}

static void null_source_diagnostics(void **state)
{
	(void)state;
	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	for (size_t i = 0; i < sizeof(queries) / sizeof(queries[0]); i++) {
		struct log_capture active = {0}, showing = {0};
		base_set_log_handler(capture_log, &active);
		bool active_result = queries[i].active(NULL);
		base_set_log_handler(capture_log, &showing);
		bool showing_result = queries[i].showing(NULL);
		base_set_log_handler(saved_handler, saved_param);
		assert_false(active_result);
		assert_false(showing_result);
		assert_int_equal(active.count, 1);
		assert_int_equal(active.level, LOG_DEBUG);
		assert_string_equal(active.message, "obs_source_active: Null 'source' parameter");
		assert_int_equal(showing.count, 1);
		assert_int_equal(showing.level, LOG_DEBUG);
		assert_string_equal(showing.message, "obs_source_showing: Null 'source' parameter");
	}
}

static void independent_reference_counts(void **state)
{
	(void)state;
	struct obs_source source = {0};
	unsigned char before[sizeof(source)];
	/* Negative counts are nonzero too: characterized, not endorsed. C long
	 * limits derive from the target ABI, not a platform-observed value. */
	const long counts[] = {0, 1, 2, LONG_MAX, -1, LONG_MIN, 0};
	for (size_t i = 0; i < sizeof(counts) / sizeof(counts[0]); i++) {
		for (size_t j = 0; j < sizeof(counts) / sizeof(counts[0]); j++) {
			os_atomic_set_long(&source.activate_refs, counts[i]);
			os_atomic_set_long(&source.show_refs, counts[j]);
			source.enabled = i % 2 != 0;
			source.async_active = j % 2 != 0;
			memcpy(before, &source, sizeof(source));
			for (size_t q = 0; q < sizeof(queries) / sizeof(queries[0]); q++) {
				assert_int_equal(queries[q].active(&source), counts[i] != 0);
				assert_memory_equal(before, &source, sizeof(source));
				assert_int_equal(queries[q].showing(&source), counts[j] != 0);
				assert_memory_equal(before, &source, sizeof(source));
			}
		}
	}
}

static void independent_sources_and_repeated_queries(void **state)
{
	(void)state;
	struct obs_source first = {0}, second = {0};
	os_atomic_set_long(&first.activate_refs, 2);
	os_atomic_set_long(&second.show_refs, 3);
	for (size_t q = 0; q < sizeof(queries) / sizeof(queries[0]); q++) {
		assert_true(queries[q].active(&first));
		assert_false(queries[q].showing(&first));
		assert_false(queries[q].active(&second));
		assert_true(queries[q].showing(&second));
		assert_true(queries[q].active(&first));
		assert_true(queries[q].showing(&second));
	}
	os_atomic_set_long(&first.activate_refs, 0);
	os_atomic_set_long(&second.show_refs, 0);
	for (size_t q = 0; q < sizeof(queries) / sizeof(queries[0]); q++) {
		assert_false(queries[q].active(&first));
		assert_false(queries[q].showing(&first));
		assert_false(queries[q].active(&second));
		assert_false(queries[q].showing(&second));
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_source_diagnostics),
		cmocka_unit_test(independent_reference_counts),
		cmocka_unit_test(independent_sources_and_repeated_queries),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
