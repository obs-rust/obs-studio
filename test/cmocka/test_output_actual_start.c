/* Direct actual-library characterization of obs_output_actual_start() before
 * its extraction and Rust port (Refs #6252). Preserve these assertions
 * unchanged through the later Rust swap.
 *
 * obs_output_actual_start() is internal; obs_output_start() reaches it for an
 * output with plugin data, no start in progress and no raw delay. It pins
 * what the actual start does around the plugin's start: it waits for a stop
 * still in progress; it clears the stop code and the last error and sets
 * "starting" before the plugin starts; only a successful start takes the
 * drawn and lagged frame baseline and only a failed one clears "starting";
 * it drops one delayed-restart reference whenever the count is not 0; and it
 * then empties every caption track's queue and timestamp under the track's
 * mutex.
 *
 * The output is registered here, encoded so that creating it needs no core
 * video. The caption tracks are installed by hand (a video encoder would
 * create them) and removed before the output is released.
 *
 * obs_startup() needs a display on Linux, so there the cases skip without
 * one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/threading.h"

#define OUTPUT_ID "test_actual_start_output"

static bool obs_up;

/* What the plugin's start returns. */
static bool start_result;

/* Set when the plugin's start runs, read across threads. */
static volatile bool plugin_started;

/* What the output looked like when the plugin's start ran. */
struct seen_at_start {
	unsigned calls;
	int stop_code;
	bool last_error_cleared;
	bool starting;
};
static struct seen_at_start seen;

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "actual start output";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void output_destroy(void *data)
{
	(void)data;
}

static bool output_start(void *data)
{
	obs_output_t *output = data;
	seen.calls++;
	seen.stop_code = output->stop_code;
	seen.last_error_cleared = output->last_error_message == NULL;
	seen.starting = os_atomic_load_bool(&output->starting);
	os_atomic_set_bool(&plugin_started, true);
	return start_result;
}

static void output_stop(void *data, uint64_t ts)
{
	obs_output_t *output = data;
	(void)ts;
	os_atomic_set_bool(&output->active, false);
	obs_output_end_data_capture(output);
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (lvl > LOG_WARNING)
		return;
	vfprintf(stderr, msg, args);
	fprintf(stderr, "\n");
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}
	struct obs_output_info info = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_ENCODED,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_encoded_packet,
	};
	obs_register_output(&info);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

/* Two hand-installed caption tracks, the first and the last slot. */
static struct caption_track_data tracks[2];
static const size_t track_slots[2] = {0, MAX_OUTPUT_VIDEO_ENCODERS - 1};

static void install_tracks(obs_output_t *output)
{
	for (size_t i = 0; i < 2; i++) {
		struct caption_track_data *track = &tracks[i];
		memset(track, 0, sizeof(*track));
		assert_int_equal(pthread_mutex_init(&track->caption_mutex, NULL), 0);
		track->caption_timestamp = 12.5 + (double)i;
		track->last_caption_timestamp = 7.25 + (double)i;
		uint8_t bytes[24];
		memset(bytes, 0x5a, sizeof(bytes));
		deque_push_back(&track->caption_data, bytes, sizeof(bytes));
		output->caption_tracks[track_slots[i]] = track;
	}
}

static void remove_tracks(obs_output_t *output)
{
	for (size_t i = 0; i < 2; i++) {
		if (output->caption_tracks[track_slots[i]] != &tracks[i])
			continue;
		output->caption_tracks[track_slots[i]] = NULL;
		deque_free(&tracks[i].caption_data);
		pthread_mutex_destroy(&tracks[i].caption_mutex);
	}
}

static obs_output_t *case_output;

static int setup(void **state)
{
	(void)state;
	if (!obs_up)
		return 0;
	start_result = true;
	plugin_started = false;
	memset(&seen, 0, sizeof(seen));
	case_output = obs_output_create(OUTPUT_ID, "actual start", NULL, NULL);
	assert_non_null(case_output);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_output_t *output = case_output;
	if (!output)
		return 0;
	remove_tracks(output);
	os_atomic_set_long(&output->delay_restart_refs, 0);
	os_event_signal(output->stopping_event);
	if (os_atomic_load_bool(&output->starting) || os_atomic_load_bool(&output->active))
		obs_output_force_stop(output);
	obs_output_release(output);
	case_output = NULL;
	return 0;
}

/* Before the plugin's start: the stop code and the last error are cleared
 * and "starting" is set. A successful start leaves the output starting. */
static void clears_then_marks_starting_before_plugin(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	obs_output_set_last_error(output, "old error");

	assert_true(obs_output_start(output));
	assert_int_equal(seen.calls, 1);
	assert_int_equal(seen.stop_code, OBS_OUTPUT_SUCCESS);
	assert_true(seen.last_error_cleared);
	assert_true(seen.starting);
	assert_true(os_atomic_load_bool(&output->starting));
}

/* A failed plugin start clears "starting" again; what was cleared before it
 * stays cleared. */
static void failed_start_clears_starting(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	start_result = false;
	output->stop_code = OBS_OUTPUT_ERROR;
	obs_output_set_last_error(output, "old error");

	assert_false(obs_output_start(output));
	assert_int_equal(seen.calls, 1);
	assert_true(seen.starting);
	assert_false(os_atomic_load_bool(&output->starting));
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_null(obs_output_get_last_error(output));
}

/* Only a successful start takes the drawn and lagged frame baseline, the
 * video thread's counts at that moment (none here: no video is reset). */
static void success_takes_frame_baseline(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	output->starting_drawn_count = 77;
	output->starting_lagged_count = 88;

	assert_true(obs_output_start(output));
	assert_int_equal(output->starting_drawn_count, obs_get_total_frames());
	assert_int_equal(output->starting_lagged_count, obs_get_lagged_frames());
	assert_int_equal(output->starting_drawn_count, 0);
	assert_int_equal(output->starting_lagged_count, 0);
}

static void failed_start_keeps_frame_baseline(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	start_result = false;
	output->starting_drawn_count = 77;
	output->starting_lagged_count = 88;

	assert_false(obs_output_start(output));
	assert_int_equal(output->starting_drawn_count, 77);
	assert_int_equal(output->starting_lagged_count, 88);
}

/* One delayed-restart reference is dropped whenever the count is not 0,
 * whether the start succeeds or fails. Characterized, not endorsed: a
 * negative count (never reached) is dropped too. */
static void drops_one_restart_reference(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	const long before[] = {2, 1, 0, -1};
	const long after[] = {1, 0, 0, -2};
	for (size_t fail_start = 0; fail_start < 2; fail_start++) {
		for (size_t i = 0; i < 4; i++) {
			start_result = !fail_start;
			os_atomic_set_long(&output->delay_restart_refs, before[i]);
			os_atomic_set_bool(&output->starting, false);
			assert_int_equal(obs_output_start(output), !fail_start);
			assert_int_equal(os_atomic_load_long(&output->delay_restart_refs), after[i]);
		}
	}
	os_atomic_set_bool(&output->starting, false);
}

/* Every caption track's queue and timestamp are emptied; the last caption
 * timestamp is kept, and so is a failed start's reset. */
static void empties_caption_tracks(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	for (size_t fail_start = 0; fail_start < 2; fail_start++) {
		start_result = !fail_start;
		install_tracks(output);
		os_atomic_set_bool(&output->starting, false);
		assert_int_equal(obs_output_start(output), !fail_start);
		for (size_t i = 0; i < 2; i++) {
			assert_ptr_equal(output->caption_tracks[track_slots[i]], &tracks[i]);
			assert_true(tracks[i].caption_timestamp == 0.0);
			assert_true(tracks[i].last_caption_timestamp == 7.25 + (double)i);
			assert_int_equal(tracks[i].caption_data.size, 0);
		}
		remove_tracks(output);
	}
	os_atomic_set_bool(&output->starting, false);
}

struct start_thread {
	obs_output_t *output;
	bool result;
	volatile bool done;
};

static void *run_start(void *param)
{
	struct start_thread *t = param;
	t->result = obs_output_start(t->output);
	os_atomic_set_bool(&t->done, true);
	return NULL;
}

/* A stop still in progress (the stopping event reset) holds the start before
 * anything changes: the stop code is kept and the plugin does not start
 * until the stop ends. */
static void waits_for_stop_in_progress(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	output->stop_code = OBS_OUTPUT_DISCONNECTED;
	os_event_reset(output->stopping_event);

	struct start_thread t = {.output = output};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, run_start, &t), 0);
	os_sleep_ms(200);
	bool started_early = os_atomic_load_bool(&plugin_started);
	bool done_early = os_atomic_load_bool(&t.done);
	int stop_code_early = output->stop_code;
	os_event_signal(output->stopping_event);
	pthread_join(thread, NULL);

	assert_false(started_early);
	assert_false(done_early);
	assert_int_equal(stop_code_early, OBS_OUTPUT_DISCONNECTED);
	assert_true(t.result);
	assert_int_equal(seen.calls, 1);
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
}

/* The caption reset takes each track's mutex, after the plugin's start and
 * the restart reference drop: while the test holds the first track's mutex
 * the start has run the plugin and dropped the reference but not returned,
 * and the track is untouched. */
static void caption_reset_waits_for_track_mutex(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	os_atomic_set_long(&output->delay_restart_refs, 2);
	pthread_mutex_lock(&tracks[0].caption_mutex);

	struct start_thread t = {.output = output};
	pthread_t thread;
	if (pthread_create(&thread, NULL, run_start, &t) != 0) {
		pthread_mutex_unlock(&tracks[0].caption_mutex);
		fprintf(stderr, "pthread_create failed\n");
		fail();
	}
	for (int i = 0; i < 200 && !os_atomic_load_bool(&plugin_started); i++)
		os_sleep_ms(5);
	os_sleep_ms(200);
	bool started_early = os_atomic_load_bool(&plugin_started);
	bool done_early = os_atomic_load_bool(&t.done);
	long refs_early = os_atomic_load_long(&output->delay_restart_refs);
	size_t queued_early = tracks[0].caption_data.size;
	double timestamp_early = tracks[0].caption_timestamp;
	pthread_mutex_unlock(&tracks[0].caption_mutex);
	pthread_join(thread, NULL);

	assert_true(started_early);
	assert_false(done_early);
	assert_int_equal(refs_early, 1);
	assert_int_equal(queued_early, 24);
	assert_true(timestamp_early == 12.5);
	assert_true(t.result);
	assert_int_equal(tracks[0].caption_data.size, 0);
	assert_int_equal(tracks[1].caption_data.size, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(clears_then_marks_starting_before_plugin, setup, teardown),
		cmocka_unit_test_setup_teardown(failed_start_clears_starting, setup, teardown),
		cmocka_unit_test_setup_teardown(success_takes_frame_baseline, setup, teardown),
		cmocka_unit_test_setup_teardown(failed_start_keeps_frame_baseline, setup, teardown),
		cmocka_unit_test_setup_teardown(drops_one_restart_reference, setup, teardown),
		cmocka_unit_test_setup_teardown(empties_caption_tracks, setup, teardown),
		cmocka_unit_test_setup_teardown(waits_for_stop_in_progress, setup, teardown),
		cmocka_unit_test_setup_teardown(caption_reset_waits_for_track_mutex, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
