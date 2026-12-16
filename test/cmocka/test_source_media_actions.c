/* Characterize process_media_actions() (#5902), the drain of a source's
 * media action queue. It and obs_source_video_tick(), which runs it for a
 * source with OBS_SOURCE_CONTROLLABLE_MEDIA, are hidden, so they are reached
 * the way users reach them: the core's video thread ticks every public
 * source once a frame, after the tick callbacks of that frame. A tick
 * callback queues a batch (with the obs_source_media_*() control calls, or
 * straight into the queue for a type the calls never queue), so the whole
 * batch is waiting when the source is ticked in the same frame.
 *
 * - One tick runs every queued action, oldest first, and leaves the queue
 *   empty; an empty queue calls nothing and signals nothing.
 * - Each action calls its own info.media_* callback with the source's data
 *   (pause for play/pause, ms for set-time), then emits its signal on the
 *   source's own handler: media_pause or media_play (by pause),
 *   media_restart, media_stopped, media_next, media_previous; set-time emits
 *   none. The calldata is a fixed 128-byte stack holding only "source".
 * - The callbacks and signals run on the video thread with
 *   media_actions_mutex released, so they may queue more actions, which run
 *   in the same tick.
 * - A type outside the enum is dropped without a call or a signal; a
 *   MEDIA_ACTION_NONE in the queue ends the tick and leaves the actions
 *   behind it for the next one.
 *
 * The core needs a display and OpenGL on Linux (run under xvfb-run); the
 * cases skip without one. Each wait has a generous bound that only turns a
 * hang into a failure. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include "obs-internal.h"
#include "util/platform.h"
#include "util/threading.h"

#define TYPE_ID "test_media_actions_probe"
#define MAX_SEEN 32
#define WAIT_MS 10000

enum kind {
	KIND_PLAY_PAUSE,
	KIND_RESTART,
	KIND_STOP,
	KIND_NEXT,
	KIND_PREVIOUS,
	KIND_SET_TIME,
	KIND_SIGNAL,
};

struct seen {
	enum kind kind;
	/* pause for play/pause, ms for set-time */
	int64_t value;
	char signal[32];
	bool data_ok;
	bool unlocked;
	bool video_thread;
	long tick;
	/* the signal's calldata */
	void *source;
	bool fixed;
	size_t capacity;
	size_t size;
	size_t params;
	char name[16];
};

/* What a tick callback, a callback or a signal handler queues (once). */
typedef void (*step)(obs_source_t *source);

static pthread_mutex_t seen_mutex;
static struct seen seen[MAX_SEEN];
static size_t seen_count;
static volatile long ticks;
static bool obs_up;
static pthread_t video_thread;

/* The source under test and what the next tick queues for it. */
/* The source under test and the batch the next tick queues: the test
 * thread writes them, the tick and the media callbacks read them. */
static pthread_mutex_t arm_mutex = PTHREAD_MUTEX_INITIALIZER;
static obs_source_t *current;
static step volatile armed;

static obs_source_t *get_current(void)
{
	pthread_mutex_lock(&arm_mutex);
	obs_source_t *source = current;
	pthread_mutex_unlock(&arm_mutex);
	return source;
}

static void set_current(obs_source_t *source)
{
	pthread_mutex_lock(&arm_mutex);
	current = source;
	pthread_mutex_unlock(&arm_mutex);
}
static volatile long armed_tick;
static step on_restart;
static step on_restart_signal;

static struct seen *record(obs_source_t *source, enum kind kind)
{
	/* runs on the video thread: no assert here, an overflow is counted and
	 * fails the test's own count check */
	static struct seen overflow;
	pthread_mutex_lock(&seen_mutex);
	struct seen *s = seen_count < MAX_SEEN ? &seen[seen_count] : &overflow;
	seen_count++;
	memset(s, 0, sizeof(*s));
	s->kind = kind;
	s->tick = os_atomic_load_long(&ticks);
	/* media_actions_mutex is a plain mutex: a trylock while it is held fails */
	int locked = pthread_mutex_trylock(&source->media_actions_mutex);
	if (locked == 0)
		pthread_mutex_unlock(&source->media_actions_mutex);
	s->unlocked = locked == 0;
	s->video_thread = pthread_equal(pthread_self(), video_thread) != 0;
	return s;
}

static void recorded_done(void)
{
	pthread_mutex_unlock(&seen_mutex);
}

static size_t recorded(void)
{
	pthread_mutex_lock(&seen_mutex);
	size_t n = seen_count;
	pthread_mutex_unlock(&seen_mutex);
	return n;
}

static void reset_seen(void)
{
	pthread_mutex_lock(&seen_mutex);
	memset(seen, 0, sizeof(seen));
	seen_count = 0;
	pthread_mutex_unlock(&seen_mutex);
}

/* The type's data is the source itself. */
static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void probe_destroy(void *data)
{
	(void)data;
}

static const char *probe_name(void *unused)
{
	(void)unused;
	return "media actions probe";
}

static void call(void *data, enum kind kind, int64_t value)
{
	obs_source_t *source = data;
	struct seen *s = record(source, kind);
	s->value = value;
	s->data_ok = data == get_current();
	recorded_done();
}

static void cb_play_pause(void *data, bool pause)
{
	call(data, KIND_PLAY_PAUSE, pause);
}

static void cb_restart(void *data)
{
	call(data, KIND_RESTART, 0);
	step r = on_restart;
	on_restart = NULL;
	if (r)
		r(data);
}

static void cb_stop(void *data)
{
	call(data, KIND_STOP, 0);
}

static void cb_next(void *data)
{
	call(data, KIND_NEXT, 0);
}

static void cb_previous(void *data)
{
	call(data, KIND_PREVIOUS, 0);
}

static void cb_set_time(void *data, int64_t ms)
{
	call(data, KIND_SET_TIME, ms);
}

static size_t read_size(const uint8_t *at)
{
	size_t value;
	memcpy(&value, at, sizeof(value));
	return value;
}

/* Every signal of the source's own handler; only the media_* ones count. */
static void on_signal(void *param, const char *signal, calldata_t *data)
{
	obs_source_t *source = param;
	if (strncmp(signal, "media_", 6) != 0)
		return;
	struct seen *s = record(source, KIND_SIGNAL);
	snprintf(s->signal, sizeof(s->signal), "%s", signal);
	s->source = calldata_ptr(data, "source");
	s->fixed = data->fixed;
	s->capacity = data->capacity;
	s->size = data->size;
	/* [name size][name][data size][data]..., ending with a zero name size */
	size_t offset = 0;
	for (;;) {
		if (offset + sizeof(size_t) > data->size)
			break;
		size_t name_size = read_size(data->stack + offset);
		offset += sizeof(size_t);
		if (!name_size)
			break;
		if (!s->params)
			snprintf(s->name, sizeof(s->name), "%s", (const char *)data->stack + offset);
		offset += name_size;
		offset += sizeof(size_t) + read_size(data->stack + offset);
		s->params++;
	}
	recorded_done();
	if (strcmp(signal, "media_restart") == 0) {
		step r = on_restart_signal;
		on_restart_signal = NULL;
		if (r)
			r(source);
	}
}

/* Runs before the sources tick, on the video thread: counts the frame and
 * queues the armed batch. */
static void on_tick(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	video_thread = pthread_self();
	long tick = os_atomic_inc_long(&ticks);
	pthread_mutex_lock(&arm_mutex);
	step s = armed;
	obs_source_t *source = current;
	if (s && source)
		armed = NULL;
	pthread_mutex_unlock(&arm_mutex);
	if (s && source) {
		s(source);
		os_atomic_set_long(&armed_tick, tick);
	}
}

/* Waits until n more ticks have begun: every source has then been ticked
 * at least once since the call. */
static void wait_ticks(long n)
{
	long start = os_atomic_load_long(&ticks);
	for (int ms = 0; os_atomic_load_long(&ticks) < start + n + 1; ms++) {
		assert_true(ms < WAIT_MS);
		os_sleep_ms(1);
	}
}

/* Queues `s` from the next tick callback and waits until that tick and one
 * more have run. Returns the tick it was queued in. */
static long run_batch(step s)
{
	os_atomic_set_long(&armed_tick, 0);
	pthread_mutex_lock(&arm_mutex);
	armed = s;
	pthread_mutex_unlock(&arm_mutex);
	for (int ms = 0; !os_atomic_load_long(&armed_tick); ms++) {
		assert_true(ms < WAIT_MS);
		os_sleep_ms(1);
	}
	wait_ticks(2);
	return os_atomic_load_long(&armed_tick);
}

static int group_setup(void **state)
{
	(void)state;
	assert_int_equal(pthread_mutex_init(&seen_mutex, NULL), 0);
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 60,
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
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = false;
		return 0;
	}
	struct obs_source_info probe = {
		.id = TYPE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_CONTROLLABLE_MEDIA,
		.get_name = probe_name,
		.create = probe_create,
		.destroy = probe_destroy,
		.media_play_pause = cb_play_pause,
		.media_restart = cb_restart,
		.media_stop = cb_stop,
		.media_next = cb_next,
		.media_previous = cb_previous,
		.media_set_time = cb_set_time,
	};
	obs_register_source(&probe);
	obs_add_tick_callback(on_tick, NULL);
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_remove_tick_callback(on_tick, NULL);
		obs_shutdown();
	}
	pthread_mutex_destroy(&seen_mutex);
	return 0;
}

/* A public source of the probe type (the video thread ticks it), with its
 * own handler watched. NULL, after skip(), without a core. */
static obs_source_t *make(void)
{
	if (!obs_up) {
		skip();
		return NULL;
	}
	obs_source_t *source = obs_source_create(TYPE_ID, "media actions", NULL, NULL);
	assert_non_null(source);
	assert_ptr_equal(source->context.data, source);
	signal_handler_connect_global(obs_source_get_signal_handler(source), on_signal, source);
	reset_seen();
	set_current(source);
	return source;
}

static void release(obs_source_t *source)
{
	signal_handler_disconnect_global(obs_source_get_signal_handler(source), on_signal, source);
	set_current(NULL);
	wait_ticks(1);
	obs_source_remove(source);
	obs_source_release(source);
	obs_wait_for_destroy_queue();
	reset_seen();
}

static void check_call(size_t i, enum kind kind, int64_t value, long tick)
{
	assert_true(i < recorded());
	const struct seen *s = &seen[i];
	assert_int_equal(s->kind, kind);
	assert_int_equal(s->value, value);
	assert_true(s->data_ok);
	assert_true(s->unlocked);
	assert_true(s->video_thread);
	assert_int_equal(s->tick, tick);
}

static void check_signal(size_t i, const char *signal, obs_source_t *source, long tick)
{
	assert_true(i < recorded());
	const struct seen *s = &seen[i];
	assert_int_equal(s->kind, KIND_SIGNAL);
	assert_string_equal(s->signal, signal);
	assert_ptr_equal(s->source, source);
	assert_true(s->fixed);
	assert_int_equal(s->capacity, 128);
	assert_int_equal(s->params, 1);
	assert_string_equal(s->name, "source");
	assert_int_equal(s->size, 3 * sizeof(size_t) + sizeof("source") + sizeof(void *));
	assert_true(s->unlocked);
	assert_true(s->video_thread);
	assert_int_equal(s->tick, tick);
}

static void queue_nothing(obs_source_t *source)
{
	(void)source;
}

/* Nothing queued: the ticks call nothing and signal nothing. */
static void empty_queue_does_nothing(void **state)
{
	(void)state;
	obs_source_t *source = make();
	if (!source)
		return;
	run_batch(queue_nothing);
	wait_ticks(3);
	assert_int_equal(recorded(), 0);
	assert_int_equal(source->media_actions.num, 0);
	release(source);
}

static void queue_all(obs_source_t *source)
{
	obs_source_media_play_pause(source, true);
	obs_source_media_play_pause(source, false);
	obs_source_media_restart(source);
	obs_source_media_stop(source);
	obs_source_media_next(source);
	obs_source_media_previous(source);
	obs_source_media_set_time(source, 123456789012LL);
	obs_source_media_set_time(source, -5);
}

/* Every queued action runs in one tick, oldest first: its callback, then its
 * signal. */
static void each_action_calls_then_signals(void **state)
{
	(void)state;
	obs_source_t *source = make();
	if (!source)
		return;
	long tick = run_batch(queue_all);
	size_t i = 0;
	check_call(i++, KIND_PLAY_PAUSE, 1, tick);
	check_signal(i++, "media_pause", source, tick);
	check_call(i++, KIND_PLAY_PAUSE, 0, tick);
	check_signal(i++, "media_play", source, tick);
	check_call(i++, KIND_RESTART, 0, tick);
	check_signal(i++, "media_restart", source, tick);
	check_call(i++, KIND_STOP, 0, tick);
	check_signal(i++, "media_stopped", source, tick);
	check_call(i++, KIND_NEXT, 0, tick);
	check_signal(i++, "media_next", source, tick);
	check_call(i++, KIND_PREVIOUS, 0, tick);
	check_signal(i++, "media_previous", source, tick);
	/* set-time emits no signal */
	check_call(i++, KIND_SET_TIME, 123456789012LL, tick);
	check_call(i++, KIND_SET_TIME, -5, tick);
	/* and later ticks find the queue empty */
	wait_ticks(2);
	assert_int_equal(recorded(), i);
	assert_int_equal(source->media_actions.num, 0);
	release(source);
}

static void queue_next(obs_source_t *source)
{
	obs_source_media_next(source);
}

static void queue_stop(obs_source_t *source)
{
	obs_source_media_stop(source);
}

static void queue_restart_previous(obs_source_t *source)
{
	on_restart = queue_next;
	on_restart_signal = queue_stop;
	obs_source_media_restart(source);
	obs_source_media_previous(source);
}

/* The lock is released around each callback and signal: an action queued
 * from either runs in the same tick, after the ones already queued. */
static void callbacks_may_queue_more(void **state)
{
	(void)state;
	obs_source_t *source = make();
	if (!source)
		return;
	long tick = run_batch(queue_restart_previous);
	size_t i = 0;
	check_call(i++, KIND_RESTART, 0, tick);
	check_signal(i++, "media_restart", source, tick);
	check_call(i++, KIND_PREVIOUS, 0, tick);
	check_signal(i++, "media_previous", source, tick);
	check_call(i++, KIND_NEXT, 0, tick);
	check_signal(i++, "media_next", source, tick);
	check_call(i++, KIND_STOP, 0, tick);
	check_signal(i++, "media_stopped", source, tick);
	assert_int_equal(recorded(), i);
	assert_int_equal(source->media_actions.num, 0);
	release(source);
}

static void push_raw(obs_source_t *source, int type, int64_t ms)
{
	struct media_action action = {.type = (enum media_action_type)type};
	action.ms = ms;
	pthread_mutex_lock(&source->media_actions_mutex);
	da_push_back(source->media_actions, &action);
	pthread_mutex_unlock(&source->media_actions_mutex);
}

static void queue_unknown_and_none(obs_source_t *source)
{
	push_raw(source, 99, 7);
	push_raw(source, -1, 7);
	obs_source_media_stop(source);
	push_raw(source, MEDIA_ACTION_NONE, 0);
	obs_source_media_set_time(source, 42);
	obs_source_media_play_pause(source, true);
}

/* A type outside the enum is dropped with no call or signal; a
 * MEDIA_ACTION_NONE ends the tick, and what is behind it runs next tick. */
static void unknown_type_skipped_none_stops(void **state)
{
	(void)state;
	obs_source_t *source = make();
	if (!source)
		return;
	long tick = run_batch(queue_unknown_and_none);
	size_t i = 0;
	check_call(i++, KIND_STOP, 0, tick);
	check_signal(i++, "media_stopped", source, tick);
	check_call(i++, KIND_SET_TIME, 42, tick + 1);
	check_call(i++, KIND_PLAY_PAUSE, 1, tick + 1);
	check_signal(i++, "media_pause", source, tick + 1);
	assert_int_equal(recorded(), i);
	assert_int_equal(source->media_actions.num, 0);
	release(source);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(empty_queue_does_nothing),
		cmocka_unit_test(each_action_calls_then_signals),
		cmocka_unit_test(callbacks_may_queue_more),
		cmocka_unit_test(unknown_type_skipped_none_stops),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
