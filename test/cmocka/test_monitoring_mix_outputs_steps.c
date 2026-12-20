#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <cmocka.h>

#include "audio-monitoring/monitoring-mix-outputs.h"
#include "media-io/audio-io.h"
#include "util/bmem.h"
#include "util/platform.h"

/* Characterization of the monitoring mix's output registry, moved out of
 * libobs/audio-monitoring/monitoring-mix.c.h (#7364). The functions are
 * hidden in libobs, so this pins the C source before its Rust swap; the
 * container keeps the sources registry, the mix thread and the procs. */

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

void os_sleep_ms(uint32_t duration)
{
	(void)duration;
}

#define LOG_MAX 512

struct call {
	int callback;
	void *param;
	struct audio_data *audio;
};

static struct call calls[LOG_MAX];
static size_t call_count;

static void record(int callback, void *param, struct audio_data *audio)
{
	assert_true(call_count < LOG_MAX);
	calls[call_count].callback = callback;
	calls[call_count].param = param;
	calls[call_count].audio = audio;
	call_count++;
}

static void output_a(void *param, struct audio_data *audio)
{
	record(1, param, audio);
}

static void output_b(void *param, struct audio_data *audio)
{
	record(2, param, audio);
}

static int params[300];

static void dispatch(struct obs_monitoring_mix_outputs *outputs, struct audio_data *audio)
{
	call_count = 0;
	obs_monitoring_mix_outputs_dispatch(outputs, audio);
}

static void expect_call(size_t i, int callback, void *param, struct audio_data *audio)
{
	assert_true(i < call_count);
	assert_int_equal(calls[i].callback, callback);
	assert_ptr_equal(calls[i].param, param);
	assert_ptr_equal(calls[i].audio, audio);
}

static int setup(void **state)
{
	(void)state;
	call_count = 0;
	fail_next_alloc = false;
	return 0;
}

static void steps_create_destroy_empty(void **state)
{
	(void)state;
	struct audio_data audio = {.frames = 64};
	struct obs_monitoring_mix_outputs *outputs = obs_monitoring_mix_outputs_create();

	assert_non_null(outputs);
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 0);
	obs_monitoring_mix_outputs_destroy(outputs);
	obs_monitoring_mix_outputs_destroy(NULL);
}

static void steps_create_allocation_failure(void **state)
{
	(void)state;
	fail_next_alloc = true;
	assert_null(obs_monitoring_mix_outputs_create());
}

static void steps_null_arguments(void **state)
{
	(void)state;
	struct audio_data audio = {.frames = 64};
	struct obs_monitoring_mix_outputs *outputs = obs_monitoring_mix_outputs_create();

	assert_false(obs_monitoring_mix_outputs_connect(NULL, output_a, &params[0]));
	assert_false(obs_monitoring_mix_outputs_connect(outputs, NULL, &params[0]));
	obs_monitoring_mix_outputs_disconnect(NULL, output_a, &params[0]);
	obs_monitoring_mix_outputs_disconnect(outputs, NULL, &params[0]);
	dispatch(NULL, &audio);
	assert_int_equal(call_count, 0);

	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_a, NULL));
	dispatch(outputs, NULL);
	assert_int_equal(call_count, 0);
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 1);
	expect_call(0, 1, NULL, &audio);
	obs_monitoring_mix_outputs_destroy(outputs);
}

static void steps_connect_dispatches_same_audio(void **state)
{
	(void)state;
	struct audio_data audio = {.frames = 128, .timestamp = 42};
	struct obs_monitoring_mix_outputs *outputs = obs_monitoring_mix_outputs_create();

	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_a, &params[0]));
	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_b, &params[1]));
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 2);
	expect_call(0, 1, &params[0], &audio);
	expect_call(1, 2, &params[1], &audio);
	assert_int_equal(audio.frames, 128);
	assert_int_equal(audio.timestamp, 42);
	obs_monitoring_mix_outputs_destroy(outputs);
}

static void steps_duplicate_connect_keeps_one(void **state)
{
	(void)state;
	struct audio_data audio = {0};
	struct obs_monitoring_mix_outputs *outputs = obs_monitoring_mix_outputs_create();

	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_a, &params[0]));
	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_a, &params[0]));
	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_a, &params[1]));
	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_b, &params[0]));
	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_a, &params[1]));
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 3);
	expect_call(0, 1, &params[0], &audio);
	expect_call(1, 1, &params[1], &audio);
	expect_call(2, 2, &params[0], &audio);
	obs_monitoring_mix_outputs_destroy(outputs);
}

static void steps_disconnect_removes_only_match(void **state)
{
	(void)state;
	struct audio_data audio = {0};
	struct obs_monitoring_mix_outputs *outputs = obs_monitoring_mix_outputs_create();

	obs_monitoring_mix_outputs_connect(outputs, output_a, &params[0]);
	obs_monitoring_mix_outputs_connect(outputs, output_a, &params[1]);
	obs_monitoring_mix_outputs_connect(outputs, output_b, &params[1]);

	/* Unknown pairs are no-ops. */
	obs_monitoring_mix_outputs_disconnect(outputs, output_b, &params[0]);
	obs_monitoring_mix_outputs_disconnect(outputs, output_a, &params[2]);
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 3);

	/* The middle one goes; the others keep their order. */
	obs_monitoring_mix_outputs_disconnect(outputs, output_a, &params[1]);
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 2);
	expect_call(0, 1, &params[0], &audio);
	expect_call(1, 2, &params[1], &audio);

	/* A second disconnect of the same pair is a no-op. */
	obs_monitoring_mix_outputs_disconnect(outputs, output_a, &params[1]);
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 2);

	/* Reconnecting appends at the end. */
	obs_monitoring_mix_outputs_connect(outputs, output_a, &params[1]);
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 3);
	expect_call(0, 1, &params[0], &audio);
	expect_call(1, 2, &params[1], &audio);
	expect_call(2, 1, &params[1], &audio);

	obs_monitoring_mix_outputs_disconnect(outputs, output_a, &params[0]);
	obs_monitoring_mix_outputs_disconnect(outputs, output_b, &params[1]);
	obs_monitoring_mix_outputs_disconnect(outputs, output_a, &params[1]);
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 0);
	obs_monitoring_mix_outputs_destroy(outputs);
}

static void steps_snapshot_caps_at_256(void **state)
{
	(void)state;
	struct audio_data audio = {0};
	struct obs_monitoring_mix_outputs *outputs = obs_monitoring_mix_outputs_create();

	for (size_t i = 0; i < 300; i++) {
		assert_true(obs_monitoring_mix_outputs_connect(outputs, output_a, &params[i]));
	}
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 256);
	expect_call(0, 1, &params[0], &audio);
	expect_call(255, 1, &params[255], &audio);

	/* Entries past the cap are still registered and move up. */
	obs_monitoring_mix_outputs_disconnect(outputs, output_a, &params[0]);
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 256);
	expect_call(0, 1, &params[1], &audio);
	expect_call(255, 1, &params[256], &audio);

	/* A duplicate of an entry past the cap is still found. */
	assert_true(obs_monitoring_mix_outputs_connect(outputs, output_a, &params[299]));
	for (size_t i = 1; i < 45; i++) {
		obs_monitoring_mix_outputs_disconnect(outputs, output_a, &params[i]);
	}
	dispatch(outputs, &audio);
	assert_int_equal(call_count, 255);
	expect_call(0, 1, &params[45], &audio);
	expect_call(254, 1, &params[299], &audio);
	obs_monitoring_mix_outputs_destroy(outputs);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(steps_create_destroy_empty, setup),
		cmocka_unit_test_setup(steps_create_allocation_failure, setup),
		cmocka_unit_test_setup(steps_null_arguments, setup),
		cmocka_unit_test_setup(steps_connect_dispatches_same_audio, setup),
		cmocka_unit_test_setup(steps_duplicate_connect_keeps_one, setup),
		cmocka_unit_test_setup(steps_disconnect_removes_only_match, setup),
		cmocka_unit_test_setup(steps_snapshot_caps_at_256, setup),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
