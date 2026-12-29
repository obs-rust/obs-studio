/* A source's name read while it is renamed (#8027).
 *
 * obs_context_data_setname() replaces context.name under rename_cache_mutex,
 * keeping the old name in the rename cache, so this is a data race on the
 * pointer, not a use after free: a reader gets either the old or the new name.
 * The readers below take the pointer without that lock while another thread
 * renames the source:
 *
 *   - obs_source_copy_filters() reads a filter's name to build the copy's name
 *     (obs_source_duplicate_filters -> get_new_filter_name). The free-name
 *     search behind the copy compares against the destination's filters
 *     (obs_source_filter_name_lookup -> obs_source_get_filter_by_name(dst,
 *     ...)), which are separate copies from the source's, so renaming a source
 *     filter does not race that search; a case renames a filter attached to the
 *     destination to exercise it;
 *   - obs_source_get_filter_by_name() reads each filter's name to compare
 *     (obs_source_filter_by_name_name);
 *   - obs_source_get_name() reads the source's own name. #7748 left it without
 *     rename_cache_mutex on purpose, because a log handler that asks for the
 *     name would deadlock; it reads the pointer lock-free.
 *   - the GPU memory hook reads the owning source's name on the graphics thread
 *     (obs_gpu_owner_name / gpu_memory_created), when a source that draws
 *     creates GPU memory.
 *
 * Each case creates its sources first, then renames one of them on a worker
 * thread while the test thread runs the reader on that same source, so
 * ThreadSanitizer reports the race on the pointer. Without the atomic read the
 * reports appear; with it they do not. The cases assert only that the work
 * completes and the objects stay alive: the race itself is what the sanitizer
 * reports, not a return value.
 *
 * The read loops return a status and never call fail()/assert_*: cmocka's
 * asserts longjmp out of the test frame, and a loop runs while the rename
 * worker is live, so a longjmp would skip the stop and join in
 * run_rename_race and leave the worker running while the caller releases the
 * source. run_rename_race stops and joins the worker unconditionally and
 * returns the loop's status; each case asserts it only after the join.
 *
 * The filter and getter cases need no graphics. The GPU-owner case renders a
 * source that creates a texture on the graphics thread, so it needs the OpenGL
 * module and a display, and skips without one (run under xvfb-run). It counts
 * the successful texture allocations so it cannot pass without exercising the
 * hook.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <pthread.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/threading.h>

#define INPUT_ID "test_source_name_race_input"
#define FILTER_ID "test_source_name_race_filter"
#define DRAW_ID "test_source_name_race_draw"

/* Reader iterations for the filter cases; their reads do real work (copying
 * filters, comparing names), so 200 iterations spend enough time that the
 * rename worker's stores overlap with them. The writer renames until told to
 * stop. */
#define ROUNDS 200
/* The getter case reads a bare pointer per iteration, so it needs many more
 * iterations to spend enough time that the rename worker's stores overlap with
 * its reads. */
#define GETTER_ROUNDS 100000
/* Safety bound on the rename worker so a missed stop cannot hang the test. */
#define MAX_RENAMES 1000000
/* Frames the graphics case waits for; each frame renders the draw source and
 * so reads its name through the GPU memory hook. */
#define FRAMES 20
#define FRAME_TIMEOUT_MS 5000
#define DRAW_SIZE 32

static int obs_up;
static int graphics_up;
static os_event_t *tick_event;
static obs_scene_t *scene;
static obs_source_t *draw_source;

/* Set by the test thread, read by the rename worker. Atomic so the flag is not
 * itself a race the sanitizer would report. */
static volatile bool stop_worker;
/* Successful texture allocations in the draw source's render, counted on the
 * graphics thread. The GPU case asserts it is nonzero so it cannot pass without
 * exercising the GPU memory hook. */
static volatile long draw_allocations;

struct worker {
	obs_source_t *source;
	os_sem_t *start;
};

/* The log lines still format the names; only the output is dropped. */
static void quiet_log(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)param;
	char line[512];
	vsnprintf(line, sizeof(line), format, args);
}

/* ------------------------------------------------------------------------- */
/* source types */

static const char *type_name(void *unused)
{
	(void)unused;
	return "source name race";
}

static void *type_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void type_destroy(void *data)
{
	(void)data;
}

static uint32_t draw_width(void *data)
{
	(void)data;
	return DRAW_SIZE;
}

static uint32_t draw_height(void *data)
{
	(void)data;
	return DRAW_SIZE;
}

static void draw_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	/* Creating GPU memory on the graphics thread fires the memory hook, which
	 * reads the owning source's name (#8027, the GPU-owner reader). Count the
	 * successful allocations so the case proves this path ran. */
	gs_texture_t *tex = gs_texture_create(DRAW_SIZE, DRAW_SIZE, GS_RGBA, 1, NULL, GS_DYNAMIC);
	if (tex) {
		os_atomic_inc_long(&draw_allocations);
		gs_texture_destroy(tex);
	}
}

static void draw_tick(void *data, float seconds)
{
	(void)data;
	(void)seconds;
	/* Only the draw type installs this callback, so signal the event without
	 * reading the global draw_source (which may not be assigned yet). */
	os_event_signal(tick_event);
}

/* ------------------------------------------------------------------------- */
/* the rename worker */

static void *rename_worker(void *param)
{
	struct worker *worker = param;
	os_sem_wait(worker->start);
	for (int i = 0; i < MAX_RENAMES && !os_atomic_load_bool(&stop_worker); i++) {
		char name[32];
		snprintf(name, sizeof(name), "race-%d", i);
		obs_source_set_name(worker->source, name);
	}
	return NULL;
}

/* A read loop returns 0 on success, nonzero on failure. It must not call
 * fail()/assert_*: those longjmp out of the test frame, and the loop runs while
 * the rename worker is live, so a longjmp would skip the stop and join below.
 * run_rename_race asserts the returned status after joining. */
typedef int (*read_loop_fn)(void *);

/* Renames source until stop_worker is set, then returns. The caller starts the
 * worker, runs read_loop(param) on the test thread, then this stops and joins
 * the worker unconditionally and returns the loop's status. read_loop must read
 * the name of source (the same one being renamed) so the two race on the same
 * pointer. Nothing here may fail(): the worker must be joined before the caller
 * touches the source again, and a longjmp would skip that. */
static int run_rename_race(obs_source_t *source, read_loop_fn read_loop, void *param)
{
	os_sem_t *start;
	if (os_sem_init(&start, 0) != 0)
		return -1;
	os_atomic_store_bool(&stop_worker, false);

	struct worker worker = {.source = source, .start = start};
	pthread_t thread;
	int rc = pthread_create(&thread, NULL, rename_worker, &worker);
	if (rc != 0) {
		os_sem_destroy(start);
		return -2;
	}
	os_sem_post(start);

	int status = read_loop(param);

	/* Stop and join unconditionally, even when read_loop failed, so the worker
	 * is finished before the caller releases the source. */
	os_atomic_store_bool(&stop_worker, true);
	if (pthread_join(thread, NULL) != 0 && status == 0)
		status = -3;
	os_sem_destroy(start);
	return status;
}

/* ------------------------------------------------------------------------- */
/* cases */

struct filter_case {
	obs_source_t *src;
	obs_source_t *dst;
};

/* The source-side readers run here while the worker renames the source's
 * filter: copying the source's filters reads the filter's name
 * (obs_source_duplicate_filters -> get_new_filter_name), and the by-name lookup
 * on src reads it to compare. */
static int filter_read_loop(void *param)
{
	struct filter_case *c = param;
	for (int i = 0; i < ROUNDS; i++) {
		obs_source_copy_filters(c->dst, c->src);
		obs_source_t *found = obs_source_get_filter_by_name(c->src, "race filter");
		if (found)
			obs_source_release(found);
	}
	return 0;
}

static void filter_name_readers_race(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *src = obs_source_create(INPUT_ID, "race src", NULL, NULL);
	obs_source_t *filter = obs_source_create_private(FILTER_ID, "race filter", NULL);
	obs_source_t *dst = obs_source_create(INPUT_ID, "race dst", NULL, NULL);
	assert_non_null(src);
	assert_non_null(filter);
	assert_non_null(dst);
	obs_source_filter_add(src, filter);

	struct filter_case c = {.src = src, .dst = dst};
	int status = run_rename_race(filter, filter_read_loop, &c);
	assert_int_equal(status, 0);

	obs_source_filter_remove(src, filter);
	obs_source_release(filter);
	obs_source_release(dst);
	obs_source_release(src);
}

/* The free-name search behind the copy reads the destination's filter names
 * (get_new_filter_name -> obs_source_filter_name_lookup ->
 * obs_source_get_filter_by_name(dst, ...)), and those are separate copies from
 * the source's. Renaming a source filter does not race that search, so this
 * case renames a filter attached to dst while the copy runs, so the search reads
 * the renamed pointer. */
static int dst_filter_read_loop(void *param)
{
	struct filter_case *c = param;
	for (int i = 0; i < ROUNDS; i++) {
		obs_source_copy_filters(c->dst, c->src);
		obs_source_t *found = obs_source_get_filter_by_name(c->dst, "race filter");
		if (found)
			obs_source_release(found);
	}
	return 0;
}

static void dst_filter_name_lookup_race(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *src = obs_source_create(INPUT_ID, "race src2", NULL, NULL);
	obs_source_t *src_filter = obs_source_create_private(FILTER_ID, "race filter", NULL);
	obs_source_t *dst = obs_source_create(INPUT_ID, "race dst2", NULL, NULL);
	obs_source_t *dst_filter = obs_source_create_private(FILTER_ID, "race filter", NULL);
	assert_non_null(src);
	assert_non_null(src_filter);
	assert_non_null(dst);
	assert_non_null(dst_filter);
	obs_source_filter_add(src, src_filter);
	obs_source_filter_add(dst, dst_filter);

	struct filter_case c = {.src = src, .dst = dst};
	int status = run_rename_race(dst_filter, dst_filter_read_loop, &c);
	assert_int_equal(status, 0);

	obs_source_filter_remove(src, src_filter);
	obs_source_filter_remove(dst, dst_filter);
	obs_source_release(src_filter);
	obs_source_release(dst_filter);
	obs_source_release(dst);
	obs_source_release(src);
}

/* obs_source_get_name() reads the source's own name lock-free (#7748), so a log
 * handler can call it. The worker renames the source while the test thread reads
 * its name; the race is on the pointer. */
static int name_read_loop(void *param)
{
	obs_source_t *src = param;
	for (int i = 0; i < GETTER_ROUNDS; i++) {
		const char *name = obs_source_get_name(src);
		if (!name)
			return -1;
	}
	return 0;
}

static void source_name_getter_race(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *src = obs_source_create(INPUT_ID, "race getter", NULL, NULL);
	assert_non_null(src);
	int status = run_rename_race(src, name_read_loop, src);
	assert_int_equal(status, 0);
	obs_source_release(src);
}

/* The graphics thread renders the draw source, whose video_render creates a
 * texture, so the GPU memory hook reads the source's name. The worker renames
 * that source. The loop waits for frames and the case asserts the successful
 * texture allocations are nonzero, so it cannot pass without exercising the
 * hook. */
static int gpu_read_loop(void *unused)
{
	(void)unused;
	os_event_reset(tick_event);
	for (int i = 0; i < FRAMES; i++) {
		if (os_event_timedwait(tick_event, FRAME_TIMEOUT_MS) != 0) {
			fprintf(stderr, "no video tick within %d ms\n", FRAME_TIMEOUT_MS);
			return -1;
		}
	}
	return 0;
}

static void gpu_owner_name_race(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (!graphics_up)
		skip();

	os_atomic_store_long(&draw_allocations, 0);
	int status = run_rename_race(draw_source, gpu_read_loop, NULL);
	assert_int_equal(status, 0);
	assert_true(os_atomic_load_long(&draw_allocations) > 0);
}

/* ------------------------------------------------------------------------- */

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_up = 1;

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai))
		return -1;

	/* The GPU-owner case renders a source, and the graphics module loads effect
	 * files from the libobs data directory during obs_reset_video(); point OBS at
	 * it so that case can come up instead of skipping. */
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
	obs_add_data_path(TEST_LIBOBS_DATA_PATH);
#pragma GCC diagnostic pop

	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = type_create,
		.destroy = type_destroy,
	};
	struct obs_source_info filter = input;
	filter.id = FILTER_ID;
	filter.type = OBS_SOURCE_TYPE_FILTER;
	struct obs_source_info draw = input;
	draw.id = DRAW_ID;
	draw.output_flags = OBS_SOURCE_VIDEO;
	draw.get_width = draw_width;
	draw.get_height = draw_height;
	draw.video_render = draw_render;
	draw.video_tick = draw_tick;
	obs_register_source(&input);
	obs_register_source(&filter);
	obs_register_source(&draw);

	if (os_event_init(&tick_event, OS_EVENT_TYPE_AUTO) != 0)
		return -1;

	/* The GPU-owner case needs the graphics module and a display. Without one
	 * the filter and getter cases still run; the graphics case skips. */
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = DRAW_SIZE,
		.base_height = DRAW_SIZE,
		.output_width = DRAW_SIZE,
		.output_height = DRAW_SIZE,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) == OBS_VIDEO_SUCCESS) {
		graphics_up = 1;
		draw_source = obs_source_create(DRAW_ID, "race draw", NULL, NULL);
		scene = obs_scene_create("race scene");
		if (!draw_source || !scene)
			return -1;
		obs_scene_add(scene, draw_source);
		obs_set_output_source(0, obs_scene_get_source(scene));
	}

	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_set_output_source(0, NULL);
		if (graphics_up) {
			obs_scene_release(scene);
			obs_wait_for_destroy_queue();
			obs_source_release(draw_source);
			obs_wait_for_destroy_queue();
		}
		obs_wait_for_destroy_queue();
		obs_shutdown();
	}
	if (tick_event) {
		os_event_destroy(tick_event);
		tick_event = NULL;
	}
	base_set_log_handler(NULL, NULL);
	obs_up = 0;
	graphics_up = 0;
	draw_source = NULL;
	scene = NULL;
	draw_allocations = 0;
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(filter_name_readers_race),
		cmocka_unit_test(dst_filter_name_lookup_race),
		cmocka_unit_test(source_name_getter_race),
		cmocka_unit_test(gpu_owner_name_race),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
