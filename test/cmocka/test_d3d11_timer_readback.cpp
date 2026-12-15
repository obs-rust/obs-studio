#include <cstdint>
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
extern "C" {
#include <cmocka.h>
}

#include "d3d11-timer-readback.hpp"

/* obs-rust/obs-studio#6896: libobs-d3d11 gs_timer_get_data and
 * gs_timer_range_get_data must call GetData with D3D11_ASYNC_GETDATA_DONOTFLUSH
 * and return false immediately on S_FALSE without spinning. */

struct FakeDisjointData {
	uint64_t Frequency;
	int Disjoint;
};

static void test_timer_returns_false_immediately_on_s_false_with_donotflush(void **state)
{
	(void)state;
	int begin_calls = 0;
	int end_calls = 0;
	unsigned int seen_flags = 0;
	uint64_t ticks = 0xDEADBEEFULL;

	const bool ok = obs_d3d11::ReadTimerNonBlocking(
		[&](void *, size_t, unsigned int flags) -> long {
			begin_calls++;
			seen_flags = flags;
			return obs_d3d11::kHResultFalse;
		},
		[&](void *, size_t, unsigned int) -> long {
			end_calls++;
			return obs_d3d11::kHResultOk;
		},
		&ticks);

	assert_false(ok);
	assert_int_equal(begin_calls, 1);
	assert_int_equal(end_calls, 0);
	assert_int_equal(seen_flags, obs_d3d11::kAsyncGetDataDoNotFlush);
	assert_int_equal(ticks, 0xDEADBEEFULL);
}

static void test_timer_returns_false_when_end_query_not_ready(void **state)
{
	(void)state;
	int end_calls = 0;
	unsigned int end_flags = 0;
	uint64_t ticks = 42;

	const bool ok = obs_d3d11::ReadTimerNonBlocking(
		[&](void *out, size_t, unsigned int) -> long {
			*static_cast<uint64_t *>(out) = 1000;
			return obs_d3d11::kHResultOk;
		},
		[&](void *, size_t, unsigned int flags) -> long {
			end_calls++;
			end_flags = flags;
			return obs_d3d11::kHResultFalse;
		},
		&ticks);

	assert_false(ok);
	assert_int_equal(end_calls, 1);
	assert_int_equal(end_flags, obs_d3d11::kAsyncGetDataDoNotFlush);
	assert_int_equal(ticks, 42);
}

static void test_timer_returns_delta_on_s_ok(void **state)
{
	(void)state;
	uint64_t ticks = 0;
	const bool ok = obs_d3d11::ReadTimerNonBlocking(
		[](void *out, size_t, unsigned int flags) -> long {
			assert_int_equal(flags, obs_d3d11::kAsyncGetDataDoNotFlush);
			*static_cast<uint64_t *>(out) = 1200;
			return obs_d3d11::kHResultOk;
		},
		[](void *out, size_t, unsigned int flags) -> long {
			assert_int_equal(flags, obs_d3d11::kAsyncGetDataDoNotFlush);
			*static_cast<uint64_t *>(out) = 4500;
			return obs_d3d11::kHResultOk;
		},
		&ticks);

	assert_true(ok);
	assert_int_equal(ticks, 3300);
}

static void test_timer_range_returns_false_immediately_on_s_false(void **state)
{
	(void)state;
	int calls = 0;
	unsigned int seen_flags = 0;
	bool disjoint = true;
	uint64_t frequency = 999;

	const bool ok = obs_d3d11::ReadTimerRangeNonBlocking<FakeDisjointData>(
		[&](void *, size_t, unsigned int flags) -> long {
			calls++;
			seen_flags = flags;
			return obs_d3d11::kHResultFalse;
		},
		&disjoint, &frequency);

	assert_false(ok);
	assert_int_equal(calls, 1);
	assert_int_equal(seen_flags, obs_d3d11::kAsyncGetDataDoNotFlush);
	assert_true(disjoint);
	assert_int_equal(frequency, 999);
}

static void test_timer_range_returns_fields_on_s_ok(void **state)
{
	(void)state;
	bool disjoint = true;
	uint64_t frequency = 0;

	const bool ok = obs_d3d11::ReadTimerRangeNonBlocking<FakeDisjointData>(
		[](void *out, size_t, unsigned int flags) -> long {
			assert_int_equal(flags, obs_d3d11::kAsyncGetDataDoNotFlush);
			auto *d = static_cast<FakeDisjointData *>(out);
			d->Frequency = 1000000000ULL;
			d->Disjoint = 0;
			return obs_d3d11::kHResultOk;
		},
		&disjoint, &frequency);

	assert_true(ok);
	assert_false(disjoint);
	assert_int_equal(frequency, 1000000000ULL);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_timer_returns_false_immediately_on_s_false_with_donotflush),
		cmocka_unit_test(test_timer_returns_false_when_end_query_not_ready),
		cmocka_unit_test(test_timer_returns_delta_on_s_ok),
		cmocka_unit_test(test_timer_range_returns_false_immediately_on_s_false),
		cmocka_unit_test(test_timer_range_returns_fields_on_s_ok),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
