/* async_mutex guards a source's preload frame (obs-rust/obs-studio#7869).
 *
 * obs_source_preload_video() replaces or refills source->async_preload_frame
 * on one thread (the Media Source's media thread) while
 * obs_source_show_preloaded_video() uploads it on another. Without a lock a
 * new size freed the frame that was being uploaded.
 *
 * The first cases need no luck and no sanitizer: the test holds async_mutex,
 * another thread makes the call, and nothing of the preload frame or the
 * texture size may change until the test lets go. The last case runs the
 * calls against each other with two frame sizes; it is for the
 * ThreadSanitizer and AddressSanitizer builds.
 *
 * The graphics context comes before async_mutex, never after it. The calls
 * run the uploads for real, so the cases need core video (under xvfb-run) and
 * skip without a display. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include <obs-internal.h>
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "test_source_preload_frame_lock_source"
#define CANVAS 16
/* How long a call gets to do what it must not do while the lock is held. */
#define HOLD_MS 300
/* How long a call gets to reach the graphics context the test holds. */
#define ARRIVE_MS 100
#define RACE_FRAMES 60

struct size {
	uint32_t width;
	uint32_t height;
};

static const struct size SMALL = {1280, 720};
static const struct size LARGE = {1920, 1080};

static bool obs_up;
static uint8_t pixels[2][1920 * 1080 * 4];

static const char *source_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "preload frame lock";
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	return source;
}

static void source_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static void quiet_log(int level, const char *format, va_list args, void *param)
{
	UNUSED_PARAMETER(level);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(args);
	UNUSED_PARAMETER(param);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);

	memset(pixels[0], 1, sizeof(pixels[0]));
	memset(pixels[1], 2, sizeof(pixels[1]));

	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 60,
		.fps_den = 1,
		.base_width = CANVAS,
		.base_height = CANVAS,
		.output_width = CANVAS,
		.output_height = CANVAS,
		.output_format = VIDEO_FORMAT_BGRA,
		.colorspace = VIDEO_CS_SRGB,
		.range = VIDEO_RANGE_FULL,
		.scale_type = OBS_SCALE_POINT,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		return 0;
	}

	struct obs_source_info source = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&source);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (obs_up)
		obs_shutdown();
	return 0;
}

/* A frame of the given size, all of its bytes `fill + 1`. */
static struct obs_source_frame bgra_frame(struct size size, int fill, uint64_t timestamp)
{
	const struct obs_source_frame frame = {
		.data = {pixels[fill]},
		.linesize = {size.width * 4},
		.width = size.width,
		.height = size.height,
		.timestamp = timestamp,
		.format = VIDEO_FORMAT_BGRA,
		.full_range = true,
	};
	return frame;
}

/* What the calls under test may change, read with async_mutex held. */
struct snap {
	const struct obs_source_frame *frame;
	uint32_t frame_width;
	uint8_t first_byte;
	uint64_t last_frame_ts;
	uint32_t async_width;
	uint32_t async_height;
};

static struct snap snap_locked(const obs_source_t *source)
{
	const struct obs_source_frame *frame = source->async_preload_frame;
	const struct snap snap = {
		.frame = frame,
		.frame_width = frame ? frame->width : 0,
		.first_byte = frame ? frame->data[0][0] : 0,
		.last_frame_ts = source->last_frame_ts,
		.async_width = source->async_width,
		.async_height = source->async_height,
	};
	return snap;
}

static struct snap snap_source(obs_source_t *source)
{
	pthread_mutex_lock(&source->async_mutex);
	const struct snap snap = snap_locked(source);
	pthread_mutex_unlock(&source->async_mutex);
	return snap;
}

static bool same(const struct snap *a, const struct snap *b)
{
	return a->frame == b->frame && a->frame_width == b->frame_width && a->first_byte == b->first_byte &&
	       a->last_frame_ts == b->last_frame_ts && a->async_width == b->async_width &&
	       a->async_height == b->async_height;
}

enum op { OP_PRELOAD, OP_SHOW, OP_SET };

struct call {
	obs_source_t *source;
	enum op op;
	struct obs_source_frame frame;
	os_event_t *started;
};

static void *call_thread(void *data)
{
	struct call *call = data;
	os_event_signal(call->started);
	switch (call->op) {
	case OP_PRELOAD:
		obs_source_preload_video(call->source, &call->frame);
		break;
	case OP_SHOW:
		obs_source_show_preloaded_video(call->source);
		break;
	case OP_SET:
		obs_source_set_video_frame(call->source, &call->frame);
		break;
	}
	return NULL;
}

/* Makes the call on another thread while this one holds async_mutex, and
 * returns whether the preload frame, last_frame_ts and the texture size stayed
 * as they were until the lock was released. With `inside_graphics` the lock is
 * taken only when the call waits for the graphics context, so what the call
 * does inside it is what gets checked. */
static bool waits_for_async_mutex(obs_source_t *source, enum op op, struct obs_source_frame frame, bool inside_graphics)
{
	struct call call = {.source = source, .op = op, .frame = frame};
	pthread_t thread;
	assert_int_equal(os_event_init(&call.started, OS_EVENT_TYPE_MANUAL), 0);

	if (inside_graphics)
		obs_enter_graphics();
	else
		pthread_mutex_lock(&source->async_mutex);

	assert_int_equal(pthread_create(&thread, NULL, call_thread, &call), 0);
	os_event_wait(call.started);

	if (inside_graphics) {
		os_sleep_ms(ARRIVE_MS);
		pthread_mutex_lock(&source->async_mutex);
	}
	const struct snap before = snap_locked(source);
	if (inside_graphics)
		obs_leave_graphics();

	bool unchanged = true;
	for (int waited = 0; unchanged && waited < HOLD_MS; waited += 5) {
		os_sleep_ms(5);
		const struct snap now = snap_locked(source);
		unchanged = same(&before, &now);
	}
	pthread_mutex_unlock(&source->async_mutex);

	pthread_join(thread, NULL);
	os_event_destroy(call.started);
	return unchanged;
}

static int setup(void **state)
{
	*state = NULL;
	if (!obs_up)
		return 0;
	obs_source_t *source = obs_source_create(SOURCE_ID, "preload frame lock source", NULL, NULL);
	if (!source)
		return -1;
	/* A small frame, preloaded and shown. */
	const struct obs_source_frame frame = bgra_frame(SMALL, 0, 100);
	obs_source_preload_video(source, &frame);
	obs_source_show_preloaded_video(source);
	*state = source;
	return 0;
}

static int teardown(void **state)
{
	obs_source_t *source = *state;
	if (source) {
		obs_source_remove(source);
		obs_source_release(source);
	}
	return 0;
}

/* The case that crashed: a frame of a new size replaces the old one. */
static void preload_of_a_new_size_waits(void **state)
{
	obs_source_t *source = *state;
	if (!source)
		skip();

	assert_true(waits_for_async_mutex(source, OP_PRELOAD, bgra_frame(LARGE, 1, 200), false));

	const struct snap after = snap_source(source);
	assert_non_null(after.frame);
	assert_int_equal(after.frame_width, LARGE.width);
	assert_int_equal(after.first_byte, 2);
	assert_int_equal(after.last_frame_ts, 200);
	/* shown only by a later obs_source_show_preloaded_video() */
	assert_int_equal(after.async_width, SMALL.width);
}

/* A frame of the same size is copied into the one there. */
static void preload_of_the_same_size_waits(void **state)
{
	obs_source_t *source = *state;
	if (!source)
		skip();
	const struct snap before = snap_source(source);

	assert_true(waits_for_async_mutex(source, OP_PRELOAD, bgra_frame(SMALL, 1, 200), false));

	const struct snap after = snap_source(source);
	assert_ptr_equal(after.frame, before.frame);
	assert_int_equal(after.first_byte, 2);
	assert_int_equal(after.last_frame_ts, 200);
}

/* The upload reads the preload frame, inside the graphics context. */
static void show_uploads_under_the_lock(void **state)
{
	obs_source_t *source = *state;
	if (!source)
		skip();
	const struct obs_source_frame frame = bgra_frame(LARGE, 1, 200);
	obs_source_preload_video(source, &frame);
	const struct snap before = snap_source(source);
	assert_int_equal(before.async_width, SMALL.width);

	assert_true(waits_for_async_mutex(source, OP_SHOW, frame, true));

	const struct snap after = snap_source(source);
	assert_ptr_equal(after.frame, before.frame);
	assert_int_equal(after.async_width, LARGE.width);
	assert_int_equal(after.async_height, LARGE.height);
}

/* obs_source_set_video_frame() does both at once. */
static void set_video_frame_waits(void **state)
{
	obs_source_t *source = *state;
	if (!source)
		skip();

	assert_true(waits_for_async_mutex(source, OP_SET, bgra_frame(LARGE, 1, 200), true));

	const struct snap after = snap_source(source);
	assert_int_equal(after.frame_width, LARGE.width);
	assert_int_equal(after.first_byte, 2);
	assert_int_equal(after.last_frame_ts, 200);
	assert_int_equal(after.async_width, LARGE.width);
}

static void *show_without_frame_thread(void *data)
{
	obs_source_show_preloaded_video(data);
	return NULL;
}

/* Without a preload frame, obs_source_show_preloaded_video() returns without
 * the graphics context: it must not wait for a frame that is being drawn. */
static void show_without_a_frame_skips_graphics(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();
	obs_source_t *source = obs_source_create(SOURCE_ID, "source without a preload frame", NULL, NULL);
	assert_non_null(source);

	/* a call that waits for the context hangs here, up to the test's limit */
	pthread_t thread;
	obs_enter_graphics();
	assert_int_equal(pthread_create(&thread, NULL, show_without_frame_thread, source), 0);
	pthread_join(thread, NULL);
	obs_leave_graphics();

	assert_false(os_atomic_load_bool(&source->async_active));
	obs_source_remove(source);
	obs_source_release(source);
}

struct race {
	obs_source_t *source;
	volatile bool done;
};

static void *race_preload_thread(void *data)
{
	struct race *race = data;
	for (int i = 0; i < RACE_FRAMES; i++) {
		/* 0 1 0 1 ...: each frame replaces the one before */
		const struct obs_source_frame frame = bgra_frame(i % 2 ? LARGE : SMALL, i % 2, 1000 + (uint64_t)i);
		obs_source_preload_video(race->source, &frame);
	}
	os_atomic_set_bool(&race->done, true);
	return NULL;
}

/* Preloads two sizes in turn while this thread shows the preload frame and
 * sets frames of its own. */
static void two_sizes_against_the_upload(void **state)
{
	struct race race = {.source = *state};
	if (!race.source)
		skip();

	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, race_preload_thread, &race), 0);
	for (int i = 0; !os_atomic_load_bool(&race.done); i++) {
		if (i % 4 == 3) {
			const struct obs_source_frame frame = bgra_frame(LARGE, 1, 500);
			obs_source_set_video_frame(race.source, &frame);
		} else {
			obs_source_show_preloaded_video(race.source);
		}
	}
	pthread_join(thread, NULL);

	obs_source_show_preloaded_video(race.source);
	const struct snap after = snap_source(race.source);
	assert_non_null(after.frame);
	assert_int_equal(after.async_width, after.frame_width);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(preload_of_a_new_size_waits, setup, teardown),
		cmocka_unit_test_setup_teardown(preload_of_the_same_size_waits, setup, teardown),
		cmocka_unit_test_setup_teardown(show_uploads_under_the_lock, setup, teardown),
		cmocka_unit_test_setup_teardown(set_video_frame_waits, setup, teardown),
		cmocka_unit_test(show_without_a_frame_skips_graphics),
		cmocka_unit_test_setup_teardown(two_sizes_against_the_upload, setup, teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
