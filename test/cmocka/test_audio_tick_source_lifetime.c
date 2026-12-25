/* Sources come and go while the audio thread mixes (#7708).
 *
 * the_source_that_added_buffering_outlives_its_log_line: the tick searches the
 * list of audio sources for the earliest timestamp under
 * audio_sources_mutex, and names the source it found in a log line after it
 * let the mutex go. A removed source is in that list, but not in the tick's
 * render order, so the tick has no reference to it:
 *
 *   1. A removed source has audio 5 s behind the mix. The tick finds it and
 *      logs "Max audio buffering reached!"; the log handler stops the audio
 *      thread there.
 *   2. This thread releases the last reference and waits until the
 *      destruction thread is past the source.
 *   3. The tick logs "adding .. milliseconds of audio buffering .. (source:
 *      <name>)" and counts the milliseconds on the source.
 *
 * Without a reference step 3 reads and writes a freed source. The C reference
 * keeps the original's behavior (an intentional difference, rust/README.md),
 * so the case is skipped there.
 *
 * sources_change_while_audio_is_mixed: capture callbacks are added and
 * removed, volume, mute and sync offset change, and sources are created and
 * destroyed, while another thread outputs audio and the audio thread mixes.
 * A removed callback's param is freed at once: obs_source_remove_audio_capture_callback()
 * returns only when no call is running. Made for ASan and TSan.
 *
 * obs_startup() needs a display on Linux; without one the cases skip. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define RATE 48000
#define FRAMES 1024
#define SEC 1000000000LL
#define WAIT_MS 5000
#define SOURCES 4
#define ROUNDS 400

static bool obs_up;
static bool c_reference;

static os_event_t *early_destroyed;
static os_event_t *marker_destroyed;

/* What the log handler does on the audio thread. */
static volatile bool armed;
static os_event_t *max_reached;
static os_event_t *go_on;
static bool destroyed_before_the_line;
static char adding_line[512];
static os_event_t *line_logged;

static void log_handler(int level, const char *format, va_list args, void *param)
{
	char line[512];
	(void)param;

	vsnprintf(line, sizeof(line), format, args);
	if (level <= LOG_ERROR)
		fprintf(stderr, "%s\n", line);
	if (!os_atomic_load_bool(&armed))
		return;

	if (strcmp(line, "Max audio buffering reached!") == 0) {
		os_event_signal(max_reached);
		os_event_timedwait(go_on, WAIT_MS * 2);
	} else if (strncmp(line, "adding ", 7) == 0) {
		os_atomic_set_bool(&armed, false);
		destroyed_before_the_line = os_event_try(early_destroyed) == 0;
		memcpy(adding_line, line, sizeof(line));
		os_event_signal(line_logged);
	}
}

static const char *source_name(void *type_data)
{
	(void)type_data;
	return "audio tick lifetime";
}

/* The source's data is the event its destroy signals, or none. */
static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)source;
	const char *kind = obs_data_get_string(settings, "kind");
	if (strcmp(kind, "early") == 0)
		return &early_destroyed;
	if (strcmp(kind, "marker") == 0)
		return &marker_destroyed;
	return &obs_up;
}

static void source_destroy(void *data)
{
	if (data != &obs_up)
		os_event_signal(*(os_event_t **)data);
}

#define AUDIO_ID "test_audio_tick_lifetime"
/* Not an audio source, so no tick ever takes a reference to it. */
#define MARKER_ID "test_audio_tick_marker"

static obs_source_t *new_source(const char *id, const char *kind)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "kind", kind);
	obs_source_t *source = obs_source_create_private(id, kind, settings);
	obs_data_release(settings);
	assert_non_null(source);
	return source;
}

/* On the audio thread, so that no tick renders the source before it is
 * removed: that would leave it pending, and a removed source is not rendered
 * again, so its audio would never count. */
static void create_early(void *param)
{
	obs_source_t *early = new_source(AUDIO_ID, "early");
	obs_source_remove(early);
	*(obs_source_t **)param = early;
}

static float samples[FRAMES * 4];

static void output(obs_source_t *source, uint32_t frames, uint64_t timestamp)
{
	struct obs_source_audio audio = {
		.data = {(const uint8_t *)samples, (const uint8_t *)samples},
		.frames = frames,
		.speakers = SPEAKERS_STEREO,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.samples_per_sec = RATE,
		.timestamp = timestamp,
	};
	obs_source_output_audio(source, &audio);
}

static void the_source_that_added_buffering_outlives_its_log_line(void **state)
{
	(void)state;
	if (!obs_up || c_reference)
		skip();

	assert_int_equal(os_event_init(&early_destroyed, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&marker_destroyed, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&max_reached, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&go_on, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&line_logged, OS_EVENT_TYPE_MANUAL), 0);

	obs_source_t *early = NULL;
	obs_queue_task(OBS_TASK_AUDIO, create_early, &early, true);
	assert_non_null(early);
	obs_source_t *marker = new_source(MARKER_ID, "marker");
	obs_source_set_sync_offset(early, -5 * SEC);

	os_atomic_set_bool(&armed, true);
	output(early, FRAMES * 4, os_gettime_ns());
	const int reached = os_event_timedwait(max_reached, WAIT_MS);

	/* The destruction thread takes one source at a time, in order: once the
	 * marker's destroy runs, `early` is freed, unless something holds it. */
	obs_source_release(early);
	obs_source_release(marker);
	const int marked = os_event_timedwait(marker_destroyed, WAIT_MS);

	os_event_signal(go_on);
	const int logged = os_event_timedwait(line_logged, WAIT_MS);
	os_atomic_set_bool(&armed, false);
	const int gone = os_event_timedwait(early_destroyed, WAIT_MS);
	obs_wait_for_destroy_queue();

	assert_int_equal(reached, 0);
	assert_int_equal(marked, 0);
	assert_int_equal(logged, 0);
	if (destroyed_before_the_line)
		fail_msg("the audio thread used a source after its destroy");
	if (!strstr(adding_line, "(source: early)"))
		fail_msg("the log line does not name the source: %s", adding_line);
	/* the tick gives its reference back */
	assert_int_equal(gone, 0);

	os_event_destroy(early_destroyed);
	os_event_destroy(marker_destroyed);
	os_event_destroy(max_reached);
	os_event_destroy(go_on);
	os_event_destroy(line_logged);
}

struct shared {
	pthread_mutex_t mutex;
	obs_source_t *sources[SOURCES];
	volatile bool stop;
	volatile long packets;
	volatile long calls;
	volatile long wrong;
};

#define PARAM_ALIVE 0x7708L

struct capture_param {
	volatile long alive;
	struct shared *shared;
};

static void capture(void *data, obs_source_t *source, const struct audio_data *audio, bool muted)
{
	struct capture_param *param = data;
	(void)source;
	(void)muted;
	if (os_atomic_load_long(&param->alive) != PARAM_ALIVE || !audio->frames)
		os_atomic_inc_long(&param->shared->wrong);
	os_atomic_inc_long(&param->shared->calls);
}

/* A reference to one of the sources, so that its last release can be here. */
static obs_source_t *pick(struct shared *shared, size_t i)
{
	pthread_mutex_lock(&shared->mutex);
	obs_source_t *source = obs_source_get_ref(shared->sources[i % SOURCES]);
	pthread_mutex_unlock(&shared->mutex);
	return source;
}

static void *produce(void *data)
{
	struct shared *shared = data;
	for (size_t i = 0; !os_atomic_load_bool(&shared->stop); i++) {
		obs_source_t *source = pick(shared, i);
		output(source, FRAMES, os_gettime_ns());
		obs_source_release(source);
		os_atomic_inc_long(&shared->packets);
		if (i % 32 == 31)
			os_sleep_ms(1);
	}
	return NULL;
}

static void *change_settings(void *data)
{
	struct shared *shared = data;
	for (size_t i = 0; !os_atomic_load_bool(&shared->stop); i++) {
		obs_source_t *source = pick(shared, i / 3);
		obs_source_set_sync_offset(source, (int64_t)(i % 5) * 10000000LL);
		obs_source_set_volume(source, (float)(i % 3) * 0.5f);
		obs_source_set_muted(source, i % 7 == 0);
		obs_source_release(source);
		if (i % 32 == 31)
			os_sleep_ms(1);
	}
	return NULL;
}

static void *replace_sources(void *data)
{
	struct shared *shared = data;
	for (size_t i = 0; !os_atomic_load_bool(&shared->stop); i++) {
		obs_source_t *source = new_source(AUDIO_ID, "stress");
		pthread_mutex_lock(&shared->mutex);
		obs_source_t *old = shared->sources[i % SOURCES];
		shared->sources[i % SOURCES] = source;
		pthread_mutex_unlock(&shared->mutex);
		if (i % 2)
			obs_source_remove(old);
		obs_source_release(old);
		os_sleep_ms(1);
	}
	return NULL;
}

static void sources_change_while_audio_is_mixed(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	struct shared shared = {0};
	assert_int_equal(pthread_mutex_init(&shared.mutex, NULL), 0);
	for (size_t i = 0; i < SOURCES; i++)
		shared.sources[i] = new_source(AUDIO_ID, "stress");

	void *(*const run[])(void *) = {produce, change_settings, replace_sources};
	pthread_t threads[3];
	for (size_t i = 0; i < 3; i++)
		assert_int_equal(pthread_create(&threads[i], NULL, run[i], &shared), 0);

	for (size_t i = 0; i < ROUNDS; i++) {
		struct capture_param *param = malloc(sizeof(*param));
		param->alive = PARAM_ALIVE;
		param->shared = &shared;
		obs_source_t *source = pick(&shared, i);
		obs_source_add_audio_capture_callback(source, capture, param);
		os_sleep_ms(1);
		obs_source_remove_audio_capture_callback(source, capture, param);
		os_atomic_set_long(&param->alive, 0);
		free(param);
		obs_source_release(source);
	}

	os_atomic_set_bool(&shared.stop, true);
	for (size_t i = 0; i < 3; i++)
		pthread_join(threads[i], NULL);
	for (size_t i = 0; i < SOURCES; i++)
		obs_source_release(shared.sources[i]);
	obs_wait_for_destroy_queue();
	pthread_mutex_destroy(&shared.mutex);

	assert_true(shared.packets > 0);
	assert_true(shared.calls > 0);
	assert_int_equal(shared.wrong, 0);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	const char *path = getenv("LD_LIBRARY_PATH");
	c_reference = path && strstr(path, "libobs-c-reference");
	if (!getenv("DISPLAY") || !obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup needs a display\n");
		return 0;
	}
	obs_up = true;

	struct obs_video_info video = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&video) != OBS_VIDEO_SUCCESS)
		return -1;
	struct obs_source_info info = {
		.id = AUDIO_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_AUDIO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&info);
	info.id = MARKER_ID;
	info.output_flags = 0;
	obs_register_source(&info);
	return 0;
}

/* Each case gets new core audio, so with no buffering yet, and starts once its
 * thread ticks: the thread can take a second to start, and audio sent before
 * its first tick is late. */
static int start_audio(void **state)
{
	(void)state;
	struct obs_audio_info audio = {.samples_per_sec = RATE, .speakers = SPEAKERS_STEREO};
	if (!obs_up)
		return 0;
	if (!obs_reset_audio(&audio))
		return -1;
	obs_wait_for_destroy_queue();
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup(sources_change_while_audio_is_mixed, start_audio),
		cmocka_unit_test_setup(the_source_that_added_buffering_outlives_its_log_line, start_audio),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
