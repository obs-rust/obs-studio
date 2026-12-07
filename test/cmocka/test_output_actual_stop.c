/* Direct actual-library characterization of obs_output_actual_stop() before
 * its extraction and Rust port (Refs #6256). Preserve these assertions
 * unchanged through the later Rust swap.
 *
 * obs_output_actual_stop() is internal; obs_output_stop() reaches it
 * unforced for an active output with no stop in progress (after the
 * "stopping" signal), and obs_output_force_stop() reaches it forced. It pins
 * what the actual stop does around the plugin's stop: an unforced stop that
 * finds a stop already in progress changes nothing; otherwise the stopping
 * event is reset before the plugin's stop runs; a reconnect wait is told to
 * stop and, when the plugin leaves the output stopping and inactive, the
 * stop is finished for it; a forced stop of a delayed output ends the delay
 * and its capture, and runs the plugin's stop only while the delay still
 * captures; and every stop that goes on clears "starting", frees every
 * caption track's queued captions under the track's mutex (the track and
 * its other fields are kept) and clears the keyframe group tracking.
 *
 * The output is registered here, encoded so that creating it needs no core
 * video. Its plugin stop only marks the output inactive, so the output stays
 * stopping until the test ends it. The caption tracks are installed by hand
 * (a video encoder would create them) and removed before the output is
 * released.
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

#define OUTPUT_ID "test_actual_stop_output"

static bool obs_up;

/* Set when the plugin's stop runs, read across threads. */
static volatile bool plugin_stopped;

/* What the output looked like when the plugin's stop ran. */
struct seen_at_stop {
	unsigned calls;
	uint64_t ts;
	bool stopping_event_reset;
	bool starting;
	bool delay_active;
	bool delay_capturing;
};
static struct seen_at_stop seen;

/* The "stop" signals, and the code of the last one. */
static unsigned stop_signals;
static long long stop_signal_code;

/* Set by a case: the "stopping" handler resets the stopping event, as a
 * stop already in progress would have. */
static bool reset_on_stopping;

/* Set by a case: the plugin's stop leaves this stop code (0 leaves it). */
static int plugin_stop_code;

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "actual stop output";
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
	(void)data;
	return true;
}

static void output_stop(void *data, uint64_t ts)
{
	obs_output_t *output = data;
	seen.calls++;
	seen.ts = ts;
	seen.stopping_event_reset = os_event_try(output->stopping_event) == EAGAIN;
	seen.starting = os_atomic_load_bool(&output->starting);
	seen.delay_active = os_atomic_load_bool(&output->delay_active);
	seen.delay_capturing = os_atomic_load_bool(&output->delay_capturing);
	if (plugin_stop_code)
		output->stop_code = plugin_stop_code;
	os_atomic_set_bool(&output->active, false);
	os_atomic_set_bool(&plugin_stopped, true);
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

/* Two hand-installed caption tracks, the first and the last slot, each with
 * two queued captions, a timestamp and caption data. */
static struct caption_track_data tracks[2];
static const size_t track_slots[2] = {0, MAX_OUTPUT_VIDEO_ENCODERS - 1};

static struct caption_text *new_caption(const char *text)
{
	size_t len = strlen(text);
	struct caption_text *caption = bzalloc(sizeof(*caption) + len + 1);
	caption->display_duration = 2.0;
	memcpy(caption->text, text, len + 1);
	return caption;
}

static void install_tracks(obs_output_t *output)
{
	for (size_t i = 0; i < 2; i++) {
		struct caption_track_data *track = &tracks[i];
		memset(track, 0, sizeof(*track));
		assert_int_equal(pthread_mutex_init(&track->caption_mutex, NULL), 0);
		track->caption_head = new_caption("first");
		track->caption_tail = new_caption("second");
		track->caption_head->next = track->caption_tail;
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
		while (tracks[i].caption_head) {
			struct caption_text *next = tracks[i].caption_head->next;
			bfree(tracks[i].caption_head);
			tracks[i].caption_head = next;
		}
		deque_free(&tracks[i].caption_data);
		pthread_mutex_destroy(&tracks[i].caption_mutex);
	}
}

/* The stop leaves every installed track in place, its captions freed and
 * its other fields kept. */
static void assert_captions_freed(obs_output_t *output)
{
	for (size_t i = 0; i < 2; i++) {
		assert_ptr_equal(output->caption_tracks[track_slots[i]], &tracks[i]);
		assert_null(tracks[i].caption_head);
		assert_null(tracks[i].caption_tail);
		assert_true(tracks[i].caption_timestamp == 12.5 + (double)i);
		assert_true(tracks[i].last_caption_timestamp == 7.25 + (double)i);
		assert_int_equal(tracks[i].caption_data.size, 24);
	}
}

static void add_keyframe_groups(obs_output_t *output, size_t count)
{
	for (size_t i = 0; i < count; i++) {
		struct keyframe_group_data *group = da_push_back_new(output->keyframe_group_tracking);
		group->group_id = i + 1;
		group->pts = (int64_t)(100 * (i + 1));
	}
}

static void on_stopping(void *param, calldata_t *cd)
{
	(void)param;
	obs_output_t *output = calldata_ptr(cd, "output");
	if (reset_on_stopping)
		os_event_reset(output->stopping_event);
}

static void on_stop(void *param, calldata_t *cd)
{
	(void)param;
	stop_signals++;
	stop_signal_code = calldata_int(cd, "code");
}

static obs_output_t *case_output;

static int setup(void **state)
{
	(void)state;
	if (!obs_up)
		return 0;
	plugin_stopped = false;
	memset(&seen, 0, sizeof(seen));
	stop_signals = 0;
	stop_signal_code = -1;
	reset_on_stopping = false;
	plugin_stop_code = 0;
	case_output = obs_output_create(OUTPUT_ID, "actual stop", NULL, NULL);
	assert_non_null(case_output);
	signal_handler_t *sh = obs_output_get_signal_handler(case_output);
	signal_handler_connect(sh, "stopping", on_stopping, NULL);
	signal_handler_connect(sh, "stop", on_stop, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_output_t *output = case_output;
	if (!output)
		return 0;
	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_disconnect(sh, "stopping", on_stopping, NULL);
	signal_handler_disconnect(sh, "stop", on_stop, NULL);
	remove_tracks(output);
	os_atomic_set_bool(&output->active, false);
	os_atomic_set_bool(&output->reconnecting, false);
	os_atomic_set_bool(&output->delay_active, false);
	os_atomic_set_bool(&output->delay_capturing, false);
	os_atomic_set_bool(&output->starting, false);
	os_event_signal(output->stopping_event);
	obs_output_release(output);
	case_output = NULL;
	return 0;
}

/* An unforced stop that finds a stop already in progress (the stopping
 * event reset when it looks) returns before any side effect: the plugin's
 * stop does not run, "starting", the captions and the keyframe tracking are
 * kept, and the stopping event stays reset. */
static void unforced_stop_in_progress_changes_nothing(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	add_keyframe_groups(output, 3);
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->starting, true);
	reset_on_stopping = true;

	obs_output_stop(output);

	assert_int_equal(seen.calls, 0);
	assert_true(os_atomic_load_bool(&output->starting));
	assert_true(os_atomic_load_bool(&output->active));
	assert_int_equal(os_event_try(output->stopping_event), EAGAIN);
	assert_int_equal(output->keyframe_group_tracking.num, 3);
	for (size_t i = 0; i < 2; i++) {
		assert_non_null(tracks[i].caption_head);
		assert_ptr_equal(tracks[i].caption_head->next, tracks[i].caption_tail);
		assert_string_equal(tracks[i].caption_tail->text, "second");
	}
	assert_int_equal(stop_signals, 0);
}

/* An unforced stop of an active output resets the stopping event before the
 * plugin's stop, which gets the caller's timestamp; "starting" is cleared
 * after it, the captions are freed and the keyframe tracking cleared. The
 * stop is left to the plugin: no "stop" signal, the event stays reset. */
static void unforced_stop_runs_plugin_then_clears(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	add_keyframe_groups(output, 2);
	os_atomic_set_bool(&output->active, true);
	os_atomic_set_bool(&output->starting, true);

	uint64_t before = os_gettime_ns();
	obs_output_stop(output);
	uint64_t after = os_gettime_ns();

	assert_int_equal(seen.calls, 1);
	assert_true(seen.ts >= before && seen.ts <= after);
	assert_true(seen.stopping_event_reset);
	assert_true(seen.starting);
	assert_false(os_atomic_load_bool(&output->starting));
	assert_int_equal(os_event_try(output->stopping_event), EAGAIN);
	assert_int_equal(output->keyframe_group_tracking.num, 0);
	assert_captions_freed(output);
	assert_int_equal(stop_signals, 0);
}

/* A forced stop of an output that is not active still runs the plugin's
 * stop, with timestamp 0, and clears as any stop does. */
static void forced_stop_of_idle_output_runs_plugin(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	add_keyframe_groups(output, 1);
	os_atomic_set_bool(&output->starting, true);
	seen.ts = 99;

	obs_output_force_stop(output);

	assert_int_equal(seen.calls, 1);
	assert_int_equal(seen.ts, 0);
	assert_true(seen.stopping_event_reset);
	assert_true(seen.starting);
	assert_false(os_atomic_load_bool(&output->starting));
	assert_int_equal(output->keyframe_group_tracking.num, 0);
	assert_captions_freed(output);
	assert_int_equal(stop_signals, 0);
}

/* A track with nothing queued keeps its tail (the loop only runs over the
 * queue). Characterized, not endorsed: the tail is never set without a
 * head. */
static void empty_queue_keeps_tail(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	struct caption_text *head = tracks[0].caption_head;
	tracks[0].caption_head = NULL;

	obs_output_force_stop(output);

	assert_null(tracks[0].caption_head);
	assert_non_null(tracks[0].caption_tail);
	assert_null(tracks[1].caption_head);
	assert_null(tracks[1].caption_tail);
	tracks[0].caption_head = head;
}

/* Reconnecting: the reconnect wait is told to stop (its event signalled,
 * with no thread to join here), the plugin's stop runs, and since it left
 * the output stopping and inactive the stop is finished for it: the code
 * the plugin left is replaced by success, one "stop" signal with code 0 and
 * the stopping event signalled. */
static void reconnecting_stop_is_finished(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	os_atomic_set_bool(&output->reconnecting, true);
	os_event_reset(output->reconnect_stop_event);
	plugin_stop_code = OBS_OUTPUT_DISCONNECTED;

	obs_output_stop(output);

	assert_int_equal(seen.calls, 1);
	assert_true(seen.stopping_event_reset);
	assert_int_equal(os_event_try(output->reconnect_stop_event), 0);
	assert_int_equal(stop_signals, 1);
	assert_int_equal(stop_signal_code, OBS_OUTPUT_SUCCESS);
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_int_equal(os_event_try(output->stopping_event), 0);
	assert_captions_freed(output);
}

/* A forced stop of a delayed output that no longer captures ends the delay
 * and the capture (the output is inactive: one "stop" signal with code 0),
 * signals the stopping event and does not run the plugin's stop. */
static void forced_delayed_stop_not_capturing(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	add_keyframe_groups(output, 2);
	os_atomic_set_bool(&output->delay_active, true);
	os_atomic_set_bool(&output->delay_capturing, false);
	os_atomic_set_bool(&output->starting, true);
	output->stop_code = OBS_OUTPUT_ERROR;

	obs_output_force_stop(output);

	assert_int_equal(seen.calls, 0);
	assert_false(os_atomic_load_bool(&output->delay_active));
	assert_false(os_atomic_load_bool(&output->delay_capturing));
	assert_int_equal(stop_signals, 1);
	assert_int_equal(stop_signal_code, OBS_OUTPUT_SUCCESS);
	assert_int_equal(output->stop_code, OBS_OUTPUT_SUCCESS);
	assert_int_equal(os_event_try(output->stopping_event), 0);
	assert_false(os_atomic_load_bool(&output->starting));
	assert_int_equal(output->keyframe_group_tracking.num, 0);
	assert_captions_freed(output);
}

/* While the delay still captures, the forced stop ends it the same way
 * first, then runs the plugin's stop, which sees the delay flags cleared and
 * the stopping event already signalled. */
static void forced_delayed_stop_capturing_runs_plugin(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	os_atomic_set_bool(&output->delay_active, true);
	os_atomic_set_bool(&output->delay_capturing, true);

	obs_output_force_stop(output);

	assert_int_equal(seen.calls, 1);
	assert_int_equal(seen.ts, 0);
	assert_false(seen.delay_active);
	assert_false(seen.delay_capturing);
	assert_false(seen.stopping_event_reset);
	assert_int_equal(stop_signals, 1);
	assert_int_equal(stop_signal_code, OBS_OUTPUT_SUCCESS);
	assert_int_equal(os_event_try(output->stopping_event), 0);
	assert_captions_freed(output);
}

struct stop_thread {
	obs_output_t *output;
	volatile bool done;
};

static void *run_force_stop(void *param)
{
	struct stop_thread *t = param;
	obs_output_force_stop(t->output);
	os_atomic_set_bool(&t->done, true);
	return NULL;
}

/* The caption frees take each track's mutex, after the plugin's stop and
 * after "starting" is cleared: while the test holds the first track's mutex
 * the stop has run the plugin and cleared "starting" but not returned, and
 * the track's queue and the keyframe tracking are untouched. */
static void caption_frees_wait_for_track_mutex(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = case_output;
	install_tracks(output);
	add_keyframe_groups(output, 2);
	os_atomic_set_bool(&output->starting, true);
	pthread_mutex_lock(&tracks[0].caption_mutex);

	struct stop_thread t = {.output = output};
	pthread_t thread;
	if (pthread_create(&thread, NULL, run_force_stop, &t) != 0) {
		pthread_mutex_unlock(&tracks[0].caption_mutex);
		fprintf(stderr, "pthread_create failed\n");
		fail();
	}
	for (int i = 0; i < 200 && !os_atomic_load_bool(&plugin_stopped); i++)
		os_sleep_ms(5);
	os_sleep_ms(200);
	bool stopped_early = os_atomic_load_bool(&plugin_stopped);
	bool done_early = os_atomic_load_bool(&t.done);
	bool starting_early = os_atomic_load_bool(&output->starting);
	bool head_early = tracks[0].caption_head != NULL;
	size_t groups_early = output->keyframe_group_tracking.num;
	pthread_mutex_unlock(&tracks[0].caption_mutex);
	pthread_join(thread, NULL);

	assert_true(stopped_early);
	assert_false(done_early);
	assert_false(starting_early);
	assert_true(head_early);
	assert_int_equal(groups_early, 2);
	assert_true(t.done);
	assert_int_equal(output->keyframe_group_tracking.num, 0);
	assert_captions_freed(output);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(unforced_stop_in_progress_changes_nothing, setup, teardown),
		cmocka_unit_test_setup_teardown(unforced_stop_runs_plugin_then_clears, setup, teardown),
		cmocka_unit_test_setup_teardown(forced_stop_of_idle_output_runs_plugin, setup, teardown),
		cmocka_unit_test_setup_teardown(empty_queue_keeps_tail, setup, teardown),
		cmocka_unit_test_setup_teardown(reconnecting_stop_is_finished, setup, teardown),
		cmocka_unit_test_setup_teardown(forced_delayed_stop_not_capturing, setup, teardown),
		cmocka_unit_test_setup_teardown(forced_delayed_stop_capturing_runs_plugin, setup, teardown),
		cmocka_unit_test_setup_teardown(caption_frees_wait_for_track_mutex, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
