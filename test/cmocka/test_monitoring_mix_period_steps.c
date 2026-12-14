#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <cmocka.h>

#include "audio-monitoring/monitoring-mix-period.h"
#include "audio-monitoring/monitoring-mix.h"
#include "util/bmem.h"

/* Characterization of the monitoring mix's period and hardware-clock
 * refcount, moved verbatim out of libobs/audio-monitoring/monitoring-mix.c.h
 * (#6803).  The functions are hidden in libobs, so this pins the C source
 * before its Rust swap; the mixed engine and the public wrappers stay C. */

static bool fail_next_alloc;

void *bmalloc(size_t size)
{
	if (fail_next_alloc) {
		fail_next_alloc = false;
		return NULL;
	}
	return calloc(1, size);
}

void bfree(void *ptr)
{
	free(ptr);
}

bool obs_monitoring_mix_is_valid_period(uint32_t frames)
{
	return frames >= 16 && frames <= 1024 && (frames & (frames - 1)) == 0;
}

static void expect_period(const struct obs_monitoring_mix_period *period, uint32_t want)
{
	const uint32_t got = obs_monitoring_mix_period_get(period);

	if (got != want) {
		fprintf(stderr, "period %u, expected %u\n", got, want);
		fail();
	}
}

static void expect_hw_clocks(const struct obs_monitoring_mix_period *period, long want)
{
	const long got = obs_monitoring_mix_period_hw_clocks(period);

	if (got != want) {
		fprintf(stderr, "hw clocks %ld, expected %ld\n", got, want);
		fail();
	}
}

static void steps_create_destroy_defaults(void **state)
{
	(void)state;
	struct obs_monitoring_mix_period *period = obs_monitoring_mix_period_create();

	assert_non_null(period);
	expect_period(period, 256);
	expect_hw_clocks(period, 0);
	obs_monitoring_mix_period_destroy(period);
	obs_monitoring_mix_period_destroy(NULL);
}

static void steps_create_allocation_failure(void **state)
{
	(void)state;
	fail_next_alloc = true;
	assert_null(obs_monitoring_mix_period_create());
}

static void steps_set_accepts_valid_periods(void **state)
{
	(void)state;
	struct obs_monitoring_mix_period *period = obs_monitoring_mix_period_create();
	const uint32_t valid[] = {16, 32, 256, 1024, 1u << 9};

	assert_non_null(period);
	for (size_t i = 0; i < sizeof(valid) / sizeof(valid[0]); i++) {
		assert_true(obs_monitoring_mix_period_set(period, valid[i]));
		expect_period(period, valid[i]);
	}
	obs_monitoring_mix_period_destroy(period);
}

static void steps_set_rejects_invalid_periods(void **state)
{
	(void)state;
	struct obs_monitoring_mix_period *period = obs_monitoring_mix_period_create();
	const uint32_t invalid[] = {0, 1, 8, 24, 48, 2048, UINT32_MAX};

	assert_non_null(period);
	assert_true(obs_monitoring_mix_period_set(period, 512));
	for (size_t i = 0; i < sizeof(invalid) / sizeof(invalid[0]); i++) {
		assert_false(obs_monitoring_mix_period_set(period, invalid[i]));
		expect_period(period, 512);
	}
	obs_monitoring_mix_period_destroy(period);
}

static void steps_acquire_release_refcount(void **state)
{
	(void)state;
	struct obs_monitoring_mix_period *period = obs_monitoring_mix_period_create();

	assert_non_null(period);
	assert_true(obs_monitoring_mix_period_acquire(period, 512));
	expect_period(period, 512);
	expect_hw_clocks(period, 1);
	assert_true(obs_monitoring_mix_period_acquire(period, 256));
	expect_period(period, 256);
	expect_hw_clocks(period, 2);
	obs_monitoring_mix_period_release(period);
	expect_period(period, 256);
	expect_hw_clocks(period, 1);
	obs_monitoring_mix_period_release(period);
	expect_period(period, 256);
	expect_hw_clocks(period, 0);
	/* A release without an acquire is a no-op, and the count never wraps. */
	obs_monitoring_mix_period_release(period);
	expect_period(period, 256);
	expect_hw_clocks(period, 0);
	obs_monitoring_mix_period_destroy(period);
}

static void steps_acquire_larger_keeps_smaller(void **state)
{
	(void)state;
	struct obs_monitoring_mix_period *period = obs_monitoring_mix_period_create();

	assert_non_null(period);
	assert_true(obs_monitoring_mix_period_acquire(period, 512));
	assert_true(obs_monitoring_mix_period_acquire(period, 1024));
	expect_period(period, 512);
	expect_hw_clocks(period, 2);
	obs_monitoring_mix_period_release(period);
	obs_monitoring_mix_period_release(period);
	expect_period(period, 256);
	obs_monitoring_mix_period_destroy(period);
}

static void steps_acquire_rejects_invalid_period(void **state)
{
	(void)state;
	struct obs_monitoring_mix_period *period = obs_monitoring_mix_period_create();

	assert_non_null(period);
	assert_false(obs_monitoring_mix_period_acquire(period, 8));
	assert_false(obs_monitoring_mix_period_acquire(period, 2048));
	assert_false(obs_monitoring_mix_period_acquire(period, 0));
	expect_period(period, 256);
	expect_hw_clocks(period, 0);
	obs_monitoring_mix_period_destroy(period);
}

static void steps_set_while_acquired_is_kept_until_release(void **state)
{
	(void)state;
	struct obs_monitoring_mix_period *period = obs_monitoring_mix_period_create();

	assert_non_null(period);
	assert_true(obs_monitoring_mix_period_set(period, 512));
	assert_true(obs_monitoring_mix_period_acquire(period, 256));
	expect_period(period, 256);
	assert_true(obs_monitoring_mix_period_set(period, 1024));
	expect_period(period, 1024);
	obs_monitoring_mix_period_release(period);
	expect_period(period, 256);
	expect_hw_clocks(period, 0);
	obs_monitoring_mix_period_destroy(period);
}

static void steps_null_handles(void **state)
{
	(void)state;
	assert_false(obs_monitoring_mix_period_set(NULL, 256));
	assert_false(obs_monitoring_mix_period_acquire(NULL, 256));
	assert_int_equal(obs_monitoring_mix_period_get(NULL), 0);
	assert_int_equal(obs_monitoring_mix_period_hw_clocks(NULL), 0);
	obs_monitoring_mix_period_release(NULL);
	obs_monitoring_mix_period_destroy(NULL);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(steps_create_destroy_defaults),
		cmocka_unit_test(steps_create_allocation_failure),
		cmocka_unit_test(steps_set_accepts_valid_periods),
		cmocka_unit_test(steps_set_rejects_invalid_periods),
		cmocka_unit_test(steps_acquire_release_refcount),
		cmocka_unit_test(steps_acquire_larger_keeps_smaller),
		cmocka_unit_test(steps_acquire_rejects_invalid_period),
		cmocka_unit_test(steps_set_while_acquired_is_kept_until_release),
		cmocka_unit_test(steps_null_handles),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
