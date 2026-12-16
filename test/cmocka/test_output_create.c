/* Direct actual-library characterization of obs_output_create() before its
 * extraction and Rust port (Refs #6268). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * It pins: the type's defaults are on the output's own settings and the
 * output is already on the core output list when the plugin's create runs,
 * which gets those settings and the output; the "created" debug line comes
 * after the plugin's create; the ten output signals are declared; the
 * stopping event starts signalled; the reconnect defaults (2 s, 20 retries,
 * exponent 1.5 plus or minus 0.05); a raw output gets core audio and an
 * encoded one none; the output is valid with a control block that points at
 * it; each output takes the next profiler serial; a plugin create that
 * returns NULL logs an error and the output is still returned; an
 * unregistered or NULL id logs an error, keeps an owned copy of the id and
 * makes no plugin call; the caller's settings are the output's settings.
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

#define RAW_ID "test_create_raw_output"
#define ENCODED_ID "test_create_encoded_output"
#define FAILING_ID "test_create_failing_output"
#define MISSING_ID "test_create_missing_output"

static bool obs_up;

/* What happened, in order, one letter each: G (the type's get_defaults),
 * C (the plugin's create), N (the "not found" error line), F (the "failed
 * to create" error line), L (the "created" debug line). */
static char order[16];
static size_t order_len;

/* The name and id the log lines must carry, under select_mutex: the test
 * thread sets them, the thread that logs reads them. */
static pthread_mutex_t select_mutex = PTHREAD_MUTEX_INITIALIZER;
static const char *expected_name;
static const char *expected_id;

/* Seen by get_defaults. */
static obs_data_t *defaults_settings;

/* Seen by the plugin's create. */
static int create_calls;
static obs_output_t *created_output;
static obs_data_t *create_settings;
static long long default_at_create;
static bool listed_at_create;
static bool valid_at_create;
static bool control_at_create;

static void record(char letter)
{
	if (order_len < sizeof(order) - 1)
		order[order_len++] = letter;
	order[order_len] = '\0';
}

static void reset_record(void)
{
	order_len = 0;
	order[0] = '\0';
	pthread_mutex_lock(&select_mutex);
	expected_name = NULL;
	expected_id = NULL;
	pthread_mutex_unlock(&select_mutex);
	defaults_settings = NULL;
	create_calls = 0;
	created_output = NULL;
	create_settings = NULL;
	default_at_create = -1;
	listed_at_create = false;
	valid_at_create = false;
	control_at_create = false;
}

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	char text[512];
	vsnprintf(text, sizeof(text), msg, args);
	pthread_mutex_lock(&select_mutex);
	if (expected_name && expected_id) {
		char expected[256];
		snprintf(expected, sizeof(expected), "Output ID '%s' not found", expected_id);
		if (lvl == LOG_ERROR && strcmp(text, expected) == 0)
			record('N');
		snprintf(expected, sizeof(expected), "Failed to create output '%s'!", expected_name);
		if (lvl == LOG_ERROR && strcmp(text, expected) == 0)
			record('F');
		snprintf(expected, sizeof(expected), "output '%s' (%s) created", expected_name, expected_id);
		if (lvl == LOG_DEBUG && strcmp(text, expected) == 0)
			record('L');
	}
	pthread_mutex_unlock(&select_mutex);
	if (lvl > LOG_WARNING)
		return;
	fprintf(stderr, "%s\n", text);
}

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "create test";
}

static void get_defaults(obs_data_t *settings)
{
	record('G');
	defaults_settings = settings;
	obs_data_set_default_int(settings, "create_default", 7);
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	record('C');
	create_calls++;
	created_output = output;
	create_settings = settings;
	default_at_create = obs_data_get_int(settings, "create_default");
	listed_at_create = output->context.prev_next != NULL;
	valid_at_create = output->valid;
	control_at_create = output->context.control && output->context.control->object == &output->context;
	return bzalloc(1);
}

static void *failing_create(obs_data_t *settings, obs_output_t *output)
{
	record('C');
	create_calls++;
	created_output = output;
	create_settings = settings;
	return NULL;
}

static void output_destroy(void *data)
{
	bfree(data);
}

static bool output_start(void *data)
{
	(void)data;
	return true;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void output_raw_audio(void *data, struct audio_data *frames)
{
	(void)data;
	(void)frames;
}

static void output_packet(void *data, struct encoder_packet *pkt)
{
	(void)data;
	(void)pkt;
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
	struct obs_output_info raw = {
		.id = RAW_ID,
		.flags = OBS_OUTPUT_AUDIO,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.raw_audio = output_raw_audio,
		.get_defaults = get_defaults,
	};
	obs_register_output(&raw);
	struct obs_output_info encoded = {
		.id = ENCODED_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&encoded);
	struct obs_output_info failing = raw;
	failing.id = FAILING_ID;
	failing.create = failing_create;
	failing.get_defaults = NULL;
	obs_register_output(&failing);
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

static obs_output_t *create(const char *id, const char *name, obs_data_t *settings)
{
	reset_record();
	pthread_mutex_lock(&select_mutex);
	expected_name = name;
	expected_id = id;
	pthread_mutex_unlock(&select_mutex);
	return obs_output_create(id, name, settings, NULL);
}

/* A registered raw output: the defaults first, then the plugin's create on
 * a listed, valid output with its control block, then the debug line. */
static void test_registered_output(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = create(RAW_ID, "create raw", NULL);
	assert_non_null(output);

	assert_string_equal(order, "GCL");
	assert_int_equal(create_calls, 1);
	assert_ptr_equal(created_output, output);
	assert_ptr_equal(create_settings, output->context.settings);
	assert_ptr_equal(defaults_settings, output->context.settings);
	assert_int_equal(default_at_create, 7);
	assert_true(listed_at_create);
	assert_true(valid_at_create);
	assert_true(control_at_create);
	assert_non_null(output->context.data);
	assert_true(output->valid);
	assert_false(output->owns_info_id);
	assert_string_equal(output->info.id, RAW_ID);
	assert_int_equal(output->info.flags, OBS_OUTPUT_AUDIO);
	assert_true(output->info.create == output_create);
	assert_string_equal(obs_output_get_name(output), "create raw");
	assert_int_equal(output->context.type, OBS_OBJ_TYPE_OUTPUT);
	assert_non_null(output->context.destroy);
	assert_non_null(output->context.mutex);
	/* No module registered the type. */
	assert_null(output->context.owner);

	obs_output_release(output);
}

/* The ten output signals are declared (declaring one again fails), and no
 * other signal is. */
static void test_signals_declared(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	static const char *decls[] = {
		"void start(ptr output)",     "void stop(ptr output, int code)",
		"void pause(ptr output)",     "void unpause(ptr output)",
		"void starting(ptr output)",  "void stopping(ptr output)",
		"void activate(ptr output)",  "void deactivate(ptr output)",
		"void reconnect(ptr output)", "void reconnect_success(ptr output)",
	};
	obs_output_t *output = create(RAW_ID, "create signals", NULL);
	assert_non_null(output);
	signal_handler_t *signals = obs_output_get_signal_handler(output);
	assert_non_null(signals);
	reset_record();

	for (size_t i = 0; i < sizeof(decls) / sizeof(decls[0]); i++) {
		if (signal_handler_add(signals, decls[i])) {
			fprintf(stderr, "signal not declared at create: %s\n", decls[i]);
			fail();
		}
	}
	assert_true(signal_handler_add(signals, "void create_test_extra(ptr output)"));

	obs_output_release(output);
}

/* The stopping event starts signalled, the reconnect event not, and the
 * reconnect policy has its defaults. */
static void test_events_and_reconnect_defaults(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = create(RAW_ID, "create events", NULL);
	assert_non_null(output);

	assert_non_null(output->stopping_event);
	assert_int_equal(os_event_try(output->stopping_event), 0);
	/* Manual reset: still signalled. */
	assert_int_equal(os_event_try(output->stopping_event), 0);
	assert_non_null(output->reconnect_stop_event);
	assert_int_not_equal(os_event_try(output->reconnect_stop_event), 0);
	assert_int_equal(output->reconnect_retry_sec, 2);
	assert_int_equal(output->reconnect_retry_max, 20);
	/* rand_float(0) is in [-1, 1]: the jitter goes either way. */
	assert_true(output->reconnect_retry_exp >= 1.45f);
	assert_true(output->reconnect_retry_exp <= 1.55f);
	assert_int_equal(output->reconnect_retry_cur_msec, 0);
	assert_false(os_atomic_load_bool(&output->active));
	assert_false(os_atomic_load_bool(&output->data_active));

	obs_output_release(output);
}

/* A raw output gets core video and audio, an encoded one neither. */
static void test_raw_and_encoded_media(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *raw = create(RAW_ID, "create raw media", NULL);
	assert_non_null(raw);
	assert_non_null(obs_get_audio());
	assert_ptr_equal(raw->audio, obs_get_audio());
	assert_ptr_equal(raw->video, obs_get_video());

	obs_output_t *encoded = create(ENCODED_ID, "create encoded media", NULL);
	assert_non_null(encoded);
	assert_string_equal(order, "CL");
	assert_null(encoded->audio);
	assert_null(encoded->video);

	obs_output_release(encoded);
	obs_output_release(raw);
}

/* New outputs go to the head of the core list, and each takes the next
 * profiler serial. */
static void test_listed_with_next_serial(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *first = create(RAW_ID, "create first", NULL);
	obs_output_t *second = create(RAW_ID, "create second", NULL);
	assert_non_null(first);
	assert_non_null(second);

	assert_ptr_equal(second->context.next, &first->context);
	assert_ptr_equal(first->context.prev_next, &second->context.next);
	assert_true(first->profiler_serial > 0);
	assert_true(second->profiler_serial == first->profiler_serial + 1);

	obs_output_release(second);
	obs_output_release(first);
}

/* A plugin create that returns NULL logs an error; the output is still
 * returned, listed and valid, with no data. */
static void test_failed_plugin_create(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = create(FAILING_ID, "create failing", NULL);
	assert_non_null(output);

	assert_string_equal(order, "CFL");
	assert_ptr_equal(created_output, output);
	assert_null(output->context.data);
	assert_true(output->valid);
	assert_non_null(output->context.prev_next);
	assert_false(output->owns_info_id);

	obs_output_release(output);
}

/* An unregistered id: the "not found" error, an owned copy of the id, no
 * plugin call, then the "failed" error and the debug line. */
static void test_unregistered_id(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	char id[] = MISSING_ID;
	obs_output_t *output = create(id, "create missing", NULL);
	assert_non_null(output);

	assert_string_equal(order, "NFL");
	assert_int_equal(create_calls, 0);
	assert_true(output->owns_info_id);
	assert_non_null(output->info.id);
	assert_ptr_not_equal(output->info.id, id);
	assert_string_equal(output->info.id, MISSING_ID);
	assert_null(output->info.create);
	assert_int_equal(output->info.flags, 0);
	assert_null(output->context.data);
	assert_null(output->context.owner);
	assert_true(output->valid);
	assert_non_null(output->context.prev_next);
	/* Not encoded: core media. */
	assert_ptr_equal(output->audio, obs_get_audio());

	obs_output_release(output);
}

/* A NULL id is an unregistered id with no copy to keep. */
static void test_null_id(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_output_t *output = create(NULL, "create null id", NULL);
	assert_non_null(output);

	assert_int_equal(create_calls, 0);
	assert_true(output->owns_info_id);
	assert_null(output->info.id);
	assert_null(output->context.data);
	assert_true(output->valid);
	assert_non_null(output->context.prev_next);

	obs_output_release(output);
}

/* The caller's settings are the output's settings, with the type's
 * defaults added and the caller's values kept. */
static void test_caller_settings(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "caller", "kept");
	obs_output_t *output = create(RAW_ID, "create settings", settings);
	assert_non_null(output);

	assert_ptr_equal(output->context.settings, settings);
	assert_ptr_equal(create_settings, settings);
	assert_string_equal(obs_data_get_string(settings, "caller"), "kept");
	assert_int_equal(obs_data_get_int(settings, "create_default"), 7);

	obs_output_release(output);
	obs_data_release(settings);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_registered_output),
		cmocka_unit_test(test_signals_declared),
		cmocka_unit_test(test_events_and_reconnect_defaults),
		cmocka_unit_test(test_raw_and_encoded_media),
		cmocka_unit_test(test_listed_with_next_serial),
		cmocka_unit_test(test_failed_plugin_create),
		cmocka_unit_test(test_unregistered_id),
		cmocka_unit_test(test_null_id),
		cmocka_unit_test(test_caller_settings),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
