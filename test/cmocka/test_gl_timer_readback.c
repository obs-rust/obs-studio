#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include "gl-timer-readback.h"

/* obs-rust/obs-studio#6897: libobs-opengl gs_timer_get_data must honor
 * GL_QUERY_RESULT_AVAILABLE and return false immediately without calling
 * glGetQueryObjectui64v(..., GL_QUERY_RESULT) when unavailable. */

struct fake_gl_state {
	int begin_available;
	int end_available;
	uint64_t begin_ts;
	uint64_t end_ts;
	int avail_calls;
	int result_calls;
};

static int fake_is_available(unsigned int query, void *ctx)
{
	struct fake_gl_state *st = ctx;
	st->avail_calls++;
	return query == 1 ? st->begin_available : st->end_available;
}

static uint64_t fake_get_result(unsigned int query, void *ctx)
{
	struct fake_gl_state *st = ctx;
	st->result_calls++;
	return query == 1 ? st->begin_ts : st->end_ts;
}

static void test_returns_false_without_reading_result_when_end_unavailable(void **state)
{
	(void)state;
	struct fake_gl_state st = {.begin_available = 1, .end_available = 0, .begin_ts = 100, .end_ts = 500};
	uint64_t ticks = 0xCAFEBABEULL;

	assert_false(obs_gl_timer_read_nonblocking(1, 2, fake_is_available, fake_get_result, &st, &ticks));
	assert_int_equal(st.result_calls, 0);
	assert_int_equal(ticks, 0xCAFEBABEULL);
}

static void test_returns_false_without_reading_result_when_begin_unavailable(void **state)
{
	(void)state;
	struct fake_gl_state st = {.begin_available = 0, .end_available = 1, .begin_ts = 100, .end_ts = 500};
	uint64_t ticks = 77;

	assert_false(obs_gl_timer_read_nonblocking(1, 2, fake_is_available, fake_get_result, &st, &ticks));
	assert_int_equal(st.result_calls, 0);
	assert_int_equal(ticks, 77);
}

static void test_returns_delta_when_both_queries_available(void **state)
{
	(void)state;
	struct fake_gl_state st = {.begin_available = 1, .end_available = 1, .begin_ts = 1000, .end_ts = 2750};
	uint64_t ticks = 0;

	assert_true(obs_gl_timer_read_nonblocking(1, 2, fake_is_available, fake_get_result, &st, &ticks));
	assert_int_equal(st.result_calls, 2);
	assert_int_equal(ticks, 1750);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_returns_false_without_reading_result_when_end_unavailable),
		cmocka_unit_test(test_returns_false_without_reading_result_when_begin_unavailable),
		cmocka_unit_test(test_returns_delta_when_both_queries_available),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
