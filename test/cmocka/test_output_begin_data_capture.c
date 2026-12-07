/* Direct actual-library characterization of obs_output_begin_data_capture()
 * and its static obs_output_begin_data_capture_internal() before their
 * extraction and Rust port (Refs #6261). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * Output plugins call obs_output_begin_data_capture() once connected. It
 * pins: the NULL diagnostic; a delayed output begins its delayed capture
 * instead (refused while it already captures, "start" or
 * "reconnect_success" signalled with delay_capturing already set, nothing
 * else touched); an active output is refused before anything is reset;
 * otherwise the frame count and the delivered-packet flag are cleared and a
 * raw output's audio format and timestamps are reset (a conversion that is
 * set wins over the mix) before the capture check, which refuses an output
 * that lacks its audio; on success data_active is set before "activate",
 * active only after it, then "reconnect_success" (reconnecting cleared after
 * the signal), "starting" (a delay that became active meanwhile) or "start";
 * and the public wrapper clears "starting" after every call, refused ones
 * included.
 *
 * The output is registered here as a raw audio output, so that it needs core
 * audio and no encoders or core video. Its plugin stop ends the capture, so
 * releasing a begun output stops it.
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

#define OUTPUT_ID "test_begin_data_capture_output"

static bool obs_up;

/* The signals seen, in order, one letter each: a(ctivate), s(tart),
 * g (startin)g, r(econnect_success). */
static char order[16];
static size_t order_len;

/* What the output looked like at each signal. */
struct seen_at_signal {
	bool active;
	bool data_active;
	bool reconnecting;
	bool delay_capturing;
	bool starting;
};
static struct seen_at_signal at_activate, at_start, at_starting, at_reconnect;

/* Set by a case: the "activate" handler sets delay_active. */
static bool delay_on_activate;

/* Set when the NULL diagnostic is logged. */
static bool null_logged;

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "begin data capture output";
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
	(void)ts;
	obs_output_end_data_capture(data);
}

static void output_raw_audio(void *data, struct audio_data *frames)
{
	(void)data;
	(void)frames;
}

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	char text[512];
	vsnprintf(text, sizeof(text), msg, args);
	if (strcmp(text, "obs_output_begin_data_capture: Null 'output' parameter") == 0)
		null_logged = true;
	if (lvl > LOG_WARNING)
		return;
	fprintf(stderr, "%s\n", text);
}

static struct seen_at_signal snapshot(obs_output_t *output)
{
	struct seen_at_signal s = {
		.active = os_atomic_load_bool(&output->active),
		.data_active = os_atomic_load_bool(&output->data_active),
		.reconnecting = os_atomic_load_bool(&output->reconnecting),
		.delay_capturing = os_atomic_load_bool(&output->delay_capturing),
		.starting = os_atomic_load_bool(&output->starting),
	};
	return s;
}

static void record(char letter)
{
	if (order_len < sizeof(order) - 1)
		order[order_len++] = letter;
	order[order_len] = '\0';
}

static void on_activate(void *param, calldata_t *cd)
{
	(void)cd;
	obs_output_t *output = param;
	record('a');
	at_activate = snapshot(output);
	if (delay_on_activate)
		os_atomic_set_bool(&output->delay_active, true);
}

static void on_start(void *param, calldata_t *cd)
{
	(void)cd;
	record('s');
	at_start = snapshot(param);
}

static void on_starting(void *param, calldata_t *cd)
{
	(void)cd;
	record('g');
	at_starting = snapshot(param);
}

static void on_reconnect_success(void *param, calldata_t *cd)
{
	(void)cd;
	record('r');
	at_reconnect = snapshot(param);
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed: cases skip\n");
		obs_shutdown();
		return 0;
	}
	struct obs_output_info info = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AUDIO,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.raw_audio = output_raw_audio,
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

/* A new output with its signals hooked, and the values a begin resets set
 * to something else. */
static obs_output_t *new_output(void)
{
	order_len = 0;
	order[0] = '\0';
	memset(&at_activate, 0, sizeof(at_activate));
	memset(&at_start, 0, sizeof(at_start));
	memset(&at_starting, 0, sizeof(at_starting));
	memset(&at_reconnect, 0, sizeof(at_reconnect));
	delay_on_activate = false;

	obs_output_t *output = obs_output_create(OUTPUT_ID, "begin data capture", NULL, NULL);
	assert_non_null(output);
	assert_non_null(output->audio);

	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_connect(sh, "activate", on_activate, output);
	signal_handler_connect(sh, "start", on_start, output);
	signal_handler_connect(sh, "starting", on_starting, output);
	signal_handler_connect(sh, "reconnect_success", on_reconnect_success, output);

	os_atomic_set_long(&output->total_frames, 7);
	os_atomic_set_bool(&output->delivered_packet, true);
	output->audio_start_ts = 11;
	output->video_start_ts = 13;
	output->sample_rate = 1;
	output->planes = 9;
	output->audio_size = 9;
	output->interleaver_max_batch_size = 99;
	os_atomic_set_bool(&output->starting, true);
	return output;
}

/* What a begin that did not get past the active test leaves. */
static void assert_untouched(obs_output_t *output)
{
	assert_int_equal(os_atomic_load_long(&output->total_frames), 7);
	assert_true(os_atomic_load_bool(&output->delivered_packet));
	assert_int_equal(output->audio_start_ts, 11);
	assert_int_equal(output->video_start_ts, 13);
	assert_int_equal(output->sample_rate, 1);
	assert_int_equal(output->interleaver_max_batch_size, 99);
}

static void test_null_output(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	null_logged = false;
	assert_false(obs_output_begin_data_capture(NULL, 0));
	assert_true(null_logged);
}

/* A begin of an idle raw audio output: everything reset, data_active set
 * before "activate", active after it, then "start"; "starting" cleared only
 * after the signals. */
static void test_begin_idle(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output();

	assert_true(obs_output_begin_data_capture(output, 0));

	assert_string_equal(order, "as");
	assert_true(at_activate.data_active);
	assert_false(at_activate.active);
	assert_true(at_activate.starting);
	assert_true(at_start.active);
	assert_true(at_start.data_active);
	assert_true(at_start.starting);

	assert_true(os_atomic_load_bool(&output->active));
	assert_true(os_atomic_load_bool(&output->data_active));
	assert_false(os_atomic_load_bool(&output->starting));
	assert_false(os_atomic_load_bool(&output->delay_capturing));
	assert_int_equal(os_atomic_load_long(&output->total_frames), 0);
	assert_false(os_atomic_load_bool(&output->delivered_packet));
	assert_int_equal(output->audio_start_ts, 0);
	assert_int_equal(output->video_start_ts, 0);
	/* The mix: 48 kHz float planar stereo. */
	assert_int_equal(output->sample_rate, 48000);
	assert_int_equal(output->planes, 2);
	assert_int_equal(output->audio_size, 4);
	/* No encoders: no interval, batch size 0. */
	assert_int_equal(output->interleaver_max_batch_size, 0);

	obs_output_release(output);
}

/* A second begin of the active output is refused before anything is reset,
 * and still clears "starting". */
static void test_begin_active_refused(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output();
	assert_true(obs_output_begin_data_capture(output, 0));
	order_len = 0;
	order[0] = '\0';

	os_atomic_set_long(&output->total_frames, 7);
	os_atomic_set_bool(&output->delivered_packet, true);
	output->audio_start_ts = 11;
	output->video_start_ts = 13;
	output->sample_rate = 1;
	output->interleaver_max_batch_size = 99;
	os_atomic_set_bool(&output->starting, true);

	assert_false(obs_output_begin_data_capture(output, 0));

	assert_string_equal(order, "");
	assert_untouched(output);
	assert_true(os_atomic_load_bool(&output->active));
	assert_true(os_atomic_load_bool(&output->data_active));
	assert_false(os_atomic_load_bool(&output->starting));

	obs_output_release(output);
}

/* An output without its audio fails the capture check after the reset:
 * frame count, delivered flag and timestamps are cleared (the raw audio
 * format is not, with no audio), nothing is signalled, "starting" is
 * cleared. */
static void test_capture_check_refused(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output();
	audio_t *audio = output->audio;
	output->audio = NULL;

	assert_false(obs_output_begin_data_capture(output, 0));

	assert_string_equal(order, "");
	assert_int_equal(os_atomic_load_long(&output->total_frames), 0);
	assert_false(os_atomic_load_bool(&output->delivered_packet));
	assert_int_equal(output->audio_start_ts, 0);
	assert_int_equal(output->video_start_ts, 0);
	assert_int_equal(output->sample_rate, 1);
	assert_int_equal(output->planes, 9);
	assert_int_equal(output->audio_size, 9);
	assert_int_equal(output->interleaver_max_batch_size, 99);
	assert_false(os_atomic_load_bool(&output->active));
	assert_false(os_atomic_load_bool(&output->data_active));
	assert_false(os_atomic_load_bool(&output->starting));

	output->audio = audio;
	obs_output_release(output);
}

/* A set conversion replaces the mix's format in the raw reset. */
static void test_begin_with_conversion(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output();
	struct audio_convert_info conv = {
		.samples_per_sec = 44100,
		.format = AUDIO_FORMAT_16BIT,
		.speakers = SPEAKERS_MONO,
	};
	obs_output_set_audio_conversion(output, &conv);

	assert_true(obs_output_begin_data_capture(output, 0));

	assert_int_equal(output->sample_rate, 44100);
	assert_int_equal(output->planes, 1);
	assert_int_equal(output->audio_size, 2);

	obs_output_release(output);
}

/* A reconnecting output signals "reconnect_success" instead of "start",
 * still reconnecting during the signal, and is no longer after it. */
static void test_begin_reconnecting(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output();
	os_atomic_set_bool(&output->reconnecting, true);

	assert_true(obs_output_begin_data_capture(output, 0));

	assert_string_equal(order, "ar");
	assert_true(at_activate.reconnecting);
	assert_true(at_reconnect.reconnecting);
	assert_true(at_reconnect.active);
	assert_false(os_atomic_load_bool(&output->reconnecting));
	assert_true(os_atomic_load_bool(&output->active));
	assert_false(os_atomic_load_bool(&output->starting));

	obs_output_release(output);
}

/* A delay that becomes active during "activate" turns "start" into
 * "starting". */
static void test_begin_delay_turned_on(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output();
	delay_on_activate = true;

	assert_true(obs_output_begin_data_capture(output, 0));

	assert_string_equal(order, "ag");
	assert_true(at_starting.active);
	assert_true(at_starting.data_active);
	assert_false(at_starting.delay_capturing);
	assert_false(os_atomic_load_bool(&output->starting));

	os_atomic_set_bool(&output->delay_active, false);
	obs_output_release(output);
}

/* A delayed output begins its delayed capture: delay_capturing set before
 * "start", nothing else reset or set; a second begin while it captures is
 * refused; both clear "starting". */
static void test_begin_delayed(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output();
	os_atomic_set_bool(&output->delay_active, true);

	assert_true(obs_output_begin_data_capture(output, 0));

	assert_string_equal(order, "s");
	assert_true(at_start.delay_capturing);
	assert_false(at_start.active);
	assert_false(at_start.data_active);
	assert_true(at_start.starting);
	assert_true(os_atomic_load_bool(&output->delay_capturing));
	assert_false(os_atomic_load_bool(&output->active));
	assert_false(os_atomic_load_bool(&output->data_active));
	assert_false(os_atomic_load_bool(&output->starting));
	assert_untouched(output);

	order_len = 0;
	order[0] = '\0';
	os_atomic_set_bool(&output->starting, true);
	assert_false(obs_output_begin_data_capture(output, 0));
	assert_string_equal(order, "");
	assert_true(os_atomic_load_bool(&output->delay_capturing));
	assert_false(os_atomic_load_bool(&output->starting));

	os_atomic_set_bool(&output->delay_capturing, false);
	os_atomic_set_bool(&output->delay_active, false);
	obs_output_release(output);
}

/* A delayed output that is reconnecting signals "reconnect_success" and
 * clears reconnecting after it. */
static void test_begin_delayed_reconnecting(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = new_output();
	os_atomic_set_bool(&output->delay_active, true);
	os_atomic_set_bool(&output->reconnecting, true);

	assert_true(obs_output_begin_data_capture(output, 0));

	assert_string_equal(order, "r");
	assert_true(at_reconnect.reconnecting);
	assert_true(at_reconnect.delay_capturing);
	assert_false(os_atomic_load_bool(&output->reconnecting));
	assert_false(os_atomic_load_bool(&output->starting));

	os_atomic_set_bool(&output->delay_capturing, false);
	os_atomic_set_bool(&output->delay_active, false);
	obs_output_release(output);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_null_output),
		cmocka_unit_test(test_begin_idle),
		cmocka_unit_test(test_begin_active_refused),
		cmocka_unit_test(test_capture_check_refused),
		cmocka_unit_test(test_begin_with_conversion),
		cmocka_unit_test(test_begin_reconnecting),
		cmocka_unit_test(test_begin_delay_turned_on),
		cmocka_unit_test(test_begin_delayed),
		cmocka_unit_test(test_begin_delayed_reconnecting),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
