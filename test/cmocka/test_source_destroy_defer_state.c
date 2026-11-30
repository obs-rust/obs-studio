/* What obs_source_destroy_defer() does (#6001), the deferred half of a
 * source's destroy that obs_source_destroy() queues on the destruction
 * thread, read through the real libobs after the last obs_source_release():
 *
 * - the global "source_destroy" and the source's "destroy" signals fire,
 *   then the type's destroy runs once, with the data its create returned,
 *   on the destruction thread, not on the thread that released the source;
 * - a source whose create returned no data still signals, and its type's
 *   destroy does not run;
 * - one LOG_DEBUG line "source '<name>' destroyed", with a "private "
 *   prefix for a private source;
 * - the push-to-talk, push-to-mute, mute/unmute and monitoring hotkeys of a
 *   public audio source are unregistered;
 * - everything the source allocated is freed, also the copies of the id an
 *   unknown type's source owns: bnum_allocs() is back where it was.
 *
 * The core global is hidden from tests; obs_wait_for_destroy_queue() waits
 * for the destruction thread. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <obs-internal.h>
#include <util/threading.h>

#define INPUT_ID "test_source_destroy_defer_input"
#define NODATA_ID "test_source_destroy_defer_nodata"
#define AUDIO_ID "test_source_destroy_defer_audio"
#define UNKNOWN_ID "test_source_destroy_defer_unknown"

#define MAX_LOGS 256
#define MAX_EVENTS 32

struct log_capture {
	unsigned count;
	int level[MAX_LOGS];
	char message[MAX_LOGS][160];
};

static struct log_capture logs;
static pthread_mutex_t logs_mutex;

#if defined(__GNUC__) || defined(__clang__)
static void capture_log(int level, const char *format, va_list args, void *param) __attribute__((format(printf, 2, 0)));
#endif
static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	pthread_mutex_lock(&logs_mutex);
	if (logs.count < MAX_LOGS) {
		logs.level[logs.count] = level;
		vsnprintf(logs.message[logs.count], sizeof(logs.message[0]), format, args);
		logs.count++;
	}
	pthread_mutex_unlock(&logs_mutex);
}

static log_handler_t saved_handler;
static void *saved_param;

static void capture_start(void)
{
	memset(&logs, 0, sizeof(logs));
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(capture_log, NULL);
}

static void capture_stop(void)
{
	base_set_log_handler(saved_handler, saved_param);
}

/* How many messages equal `message` at `level`. */
static unsigned logged(int level, const char *message)
{
	unsigned found = 0;
	for (unsigned i = 0; i < logs.count; i++) {
		if (logs.level[i] == level && strcmp(logs.message[i], message) == 0)
			found++;
	}
	return found;
}

/* How many messages at any level end in " destroyed". */
static unsigned destroyed_lines(void)
{
	unsigned found = 0;
	for (unsigned i = 0; i < logs.count; i++) {
		size_t len = strlen(logs.message[i]);
		if (len >= 10 && strcmp(logs.message[i] + len - 10, " destroyed") == 0)
			found++;
	}
	return found;
}

/* What happened, in order, from the test thread and the destruction
 * thread alike. */
static struct {
	unsigned count;
	char text[MAX_EVENTS][64];
} events;
static pthread_mutex_t events_mutex;

static void event(const char *kind, const char *name)
{
	pthread_mutex_lock(&events_mutex);
	if (events.count < MAX_EVENTS) {
		snprintf(events.text[events.count], sizeof(events.text[0]), "%s:%s", kind, name);
		events.count++;
	}
	pthread_mutex_unlock(&events_mutex);
}

static unsigned events_of(const char *text)
{
	unsigned found = 0;
	for (unsigned i = 0; i < events.count; i++) {
		if (strcmp(events.text[i], text) == 0)
			found++;
	}
	return found;
}

/* The index of the first event equal to `text`, or -1. */
static int event_at(const char *text)
{
	for (unsigned i = 0; i < events.count; i++) {
		if (strcmp(events.text[i], text) == 0)
			return (int)i;
	}
	return -1;
}

static pthread_t test_thread;
static volatile long destroys_off_test_thread;
static volatile long destroys_on_test_thread;
static void *last_created;
static void *last_destroyed;

static void reset(void)
{
	memset(&events, 0, sizeof(events));
	destroys_off_test_thread = 0;
	destroys_on_test_thread = 0;
	last_created = NULL;
	last_destroyed = NULL;
}

/* Each source's data is a copy of its name, for the destroy event. */
static const char *probe_name(void *unused)
{
	(void)unused;
	return "destroy defer probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	last_created = bstrdup(obs_source_get_name(source));
	return last_created;
}

static void *nodata_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return NULL;
}

static void probe_destroy(void *data)
{
	if (pthread_equal(pthread_self(), test_thread))
		os_atomic_inc_long(&destroys_on_test_thread);
	else
		os_atomic_inc_long(&destroys_off_test_thread);
	last_destroyed = data;
	event("destroy", data);
	bfree(data);
}

static uint32_t probe_size(void *data)
{
	(void)data;
	return 16;
}

static void probe_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static struct obs_source_info input_info = {
	.id = INPUT_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static struct obs_source_info nodata_info = {
	.id = NODATA_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = probe_name,
	.create = nodata_create,
	.destroy = probe_destroy,
	.get_width = probe_size,
	.get_height = probe_size,
	.video_render = probe_render,
};

static struct obs_source_info audio_info = {
	.id = AUDIO_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_AUDIO,
	.get_name = probe_name,
	.create = probe_create,
	.destroy = probe_destroy,
};

static int setup(void **unused)
{
	(void)unused;
	test_thread = pthread_self();
	if (pthread_mutex_init(&logs_mutex, NULL) != 0 || pthread_mutex_init(&events_mutex, NULL) != 0)
		return -1;
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&input_info);
	obs_register_source(&nodata_info);
	obs_register_source(&audio_info);
	return 0;
}

static int teardown(void **unused)
{
	(void)unused;
	obs_shutdown();
	pthread_mutex_destroy(&events_mutex);
	pthread_mutex_destroy(&logs_mutex);
	return 0;
}

static void release(obs_source_t *source)
{
	obs_source_release(source);
	obs_wait_for_destroy_queue();
}

static void on_source_destroy(void *param, calldata_t *data)
{
	(void)param;
	obs_source_t *source = calldata_ptr(data, "source");
	event("source_destroy", obs_source_get_name(source));
}

static void on_destroy(void *param, calldata_t *data)
{
	(void)param;
	obs_source_t *source = calldata_ptr(data, "source");
	event("destroy_signal", obs_source_get_name(source));
}

static void type_destroy_runs_once_after_the_signals(void **unused)
{
	(void)unused;
	reset();
	signal_handler_connect(obs_get_signal_handler(), "source_destroy", on_source_destroy, NULL);

	obs_source_t *source = obs_source_create(INPUT_ID, "deferred", NULL, NULL);
	assert_non_null(source);
	void *data = last_created;
	assert_non_null(data);
	signal_handler_connect(obs_source_get_signal_handler(source), "destroy", on_destroy, NULL);

	release(source);
	signal_handler_disconnect(obs_get_signal_handler(), "source_destroy", on_source_destroy, NULL);

	int global = event_at("source_destroy:deferred");
	int local = event_at("destroy_signal:deferred");
	int type = event_at("destroy:deferred");
	assert_true(global >= 0 && local > global && type > local);
	assert_int_equal(events.count, 3);
	/* Once, with its own data, on the destruction thread. */
	assert_ptr_equal(last_destroyed, data);
	assert_int_equal(destroys_off_test_thread, 1);
	assert_int_equal(destroys_on_test_thread, 0);
}

static void source_without_data_skips_type_destroy(void **unused)
{
	(void)unused;
	reset();
	signal_handler_connect(obs_get_signal_handler(), "source_destroy", on_source_destroy, NULL);

	obs_source_t *source = obs_source_create(NODATA_ID, "no data", NULL, NULL);
	assert_non_null(source);
	assert_null(source->context.data);
	signal_handler_connect(obs_source_get_signal_handler(source), "destroy", on_destroy, NULL);

	release(source);
	signal_handler_disconnect(obs_get_signal_handler(), "source_destroy", on_source_destroy, NULL);

	assert_int_equal(events_of("source_destroy:no data"), 1);
	assert_int_equal(events_of("destroy_signal:no data"), 1);
	assert_int_equal(destroys_off_test_thread + destroys_on_test_thread, 0);
	assert_int_equal(events.count, 2);
}

static void destroyed_line_names_private_sources(void **unused)
{
	(void)unused;
	reset();
	obs_source_t *source = obs_source_create(INPUT_ID, "public logged", NULL, NULL);
	obs_source_t *hidden = obs_source_create_private(INPUT_ID, "private logged", NULL);
	assert_non_null(source);
	assert_non_null(hidden);

	capture_start();
	release(source);
	release(hidden);
	capture_stop();

	assert_int_equal(logged(LOG_DEBUG, "source 'public logged' destroyed"), 1);
	assert_int_equal(logged(LOG_DEBUG, "private source 'private logged' destroyed"), 1);
	assert_int_equal(destroyed_lines(), 2);
	assert_int_equal(events_of("destroy:public logged"), 1);
	assert_int_equal(events_of("destroy:private logged"), 1);
}

static bool count_source_hotkey(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	(void)id;
	if (obs_hotkey_get_registerer_type(key) == OBS_HOTKEY_REGISTERER_SOURCE)
		(*(size_t *)data)++;
	return true;
}

static size_t source_hotkeys(void)
{
	size_t count = 0;
	obs_enum_hotkeys(count_source_hotkey, &count);
	return count;
}

static void audio_hotkeys_are_unregistered(void **unused)
{
	(void)unused;
	reset();
	size_t before = source_hotkeys();

	obs_source_t *source = obs_source_create(AUDIO_ID, "audio hotkeys", NULL, NULL);
	assert_non_null(source);
	assert_int_not_equal(source->push_to_talk_key, OBS_INVALID_HOTKEY_ID);
	assert_int_not_equal(source->push_to_mute_key, OBS_INVALID_HOTKEY_ID);
	assert_int_not_equal(source->mute_unmute_key, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_not_equal(source->monitor_on_off_key, OBS_INVALID_HOTKEY_PAIR_ID);
	/* Push-to-talk, push-to-mute and two pairs of two. */
	assert_int_equal(source_hotkeys(), before + 6);

	release(source);
	assert_int_equal(source_hotkeys(), before);
	assert_int_equal(events_of("destroy:audio hotkeys"), 1);
}

/* One create and destroy of `id`; the source's ids are its own copies when
 * `owned`. */
static void create_and_destroy(const char *id, const char *name, bool owned)
{
	obs_source_t *source = obs_source_create(id, name, NULL, NULL);
	assert_non_null(source);
	assert_int_equal(source->owns_info_id, owned);
	assert_string_equal(source->info.id, id);
	release(source);
}

static void everything_allocated_is_freed(void **unused)
{
	(void)unused;
	reset();
	capture_start();
	/* A first round for what the core allocates once and keeps. */
	create_and_destroy(UNKNOWN_ID, "unknown warmup", true);
	create_and_destroy(INPUT_ID, "known warmup", false);
	create_and_destroy(AUDIO_ID, "audio warmup", false);

	long before = bnum_allocs();
	create_and_destroy(UNKNOWN_ID, "unknown type", true);
	assert_int_equal(bnum_allocs(), before);
	create_and_destroy(INPUT_ID, "known type", false);
	assert_int_equal(bnum_allocs(), before);
	create_and_destroy(AUDIO_ID, "audio type", false);
	assert_int_equal(bnum_allocs(), before);
	capture_stop();

	assert_int_equal(logged(LOG_DEBUG, "source 'unknown type' destroyed"), 1);
	assert_int_equal(events_of("destroy:known type"), 1);
	assert_int_equal(events_of("destroy:audio type"), 1);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(type_destroy_runs_once_after_the_signals),
		cmocka_unit_test(source_without_data_skips_type_destroy),
		cmocka_unit_test(destroyed_line_names_private_sources),
		cmocka_unit_test(audio_hotkeys_are_unregistered),
		cmocka_unit_test(everything_allocated_is_freed),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
