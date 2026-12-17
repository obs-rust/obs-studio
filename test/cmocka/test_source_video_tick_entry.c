/* Characterize obs_source_video_tick() itself (#5964), the shell around its
 * steps, through the real libobs (hybrid and the C reference). The steps
 * have their own tests (test_source_video_tick_callbacks,
 * test_source_async_tick_entry, test_source_media_actions); this checks
 * what only the shell does:
 * - The plugin's video_tick is called once a tick with the source's data
 *   and the tick's seconds, after the show and activate edges, and not at
 *   all for a source without data (its create returned NULL).
 * - async_rendered and deinterlace_rendered are cleared after the plugin's
 *   video_tick, so what the callback sets is gone when the next tick
 *   begins, and the callback always finds them false.
 * - The activate count is loaded after the show edge ran: a show callback
 *   that raises it activates the source in the same tick, and a hide
 *   callback that drops it deactivates the source in the same tick.
 * - filter_texrender is reset once every tick before the plugin's
 *   video_tick: a texrender the callback renders into is free again in the
 *   next tick.
 * The function is hidden, so it is reached the way users reach it: the
 * core's video thread ticks every source once a frame, and a tick callback
 * (which libobs runs before it ticks the sources) marks where each tick
 * begins. The source is in no scene, so nothing renders it. These are
 * characterized, not endorsed. The core needs a display and OpenGL on Linux
 * (run under xvfb-run); the cases skip without one. Each wait has a
 * generous bound that only turns a hang into a failure. */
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

#define FULL_ID "test_vte_full"
#define NO_DATA_ID "test_vte_no_data"

#define MAX_EVENTS 256
#define WAIT_MS 10000

/* One thing that happened on the video thread: "tick" (a tick began),
 * "show", "hide", "activate", "deactivate" or "video_tick" (the type's
 * callbacks), with the callback's data, and for video_tick the seconds and
 * what it found. */
struct event {
	char what[16];
	const void *data;
	float seconds;
	bool async_rendered;
	bool deinterlace_rendered;
	bool texrender_free;
};

static pthread_mutex_t event_mutex;
static struct event events[MAX_EVENTS];
static size_t event_count;
static volatile long ticks;
static bool obs_up;

/* What the callbacks do besides recording, set by the case. */
static volatile bool set_rendered;
static volatile bool raise_activate_on_show;
static volatile bool drop_activate_on_hide;
static volatile bool render_texrender;
/* What a tick callback found when the tick began. */
static volatile long rendered_at_tick_start;

static obs_source_t *watched;
/* A texrender for the video thread to install as the source's
 * filter_texrender, under event_mutex: libobs reads that field on the video
 * thread without a lock, so the test does not write it from another (#7020). */
static gs_texrender_t *pending_texrender;

static void record(const char *what, const void *data, float seconds, bool async_rendered, bool deinterlace_rendered,
		   bool texrender_free)
{
	pthread_mutex_lock(&event_mutex);
	if (event_count < MAX_EVENTS) {
		struct event *e = &events[event_count];
		snprintf(e->what, sizeof(e->what), "%s", what);
		e->data = data;
		e->seconds = seconds;
		e->async_rendered = async_rendered;
		e->deinterlace_rendered = deinterlace_rendered;
		e->texrender_free = texrender_free;
	}
	event_count++;
	pthread_mutex_unlock(&event_mutex);
}

static size_t recorded(void)
{
	pthread_mutex_lock(&event_mutex);
	size_t count = event_count;
	pthread_mutex_unlock(&event_mutex);
	return count;
}

static void reset_events(void)
{
	pthread_mutex_lock(&event_mutex);
	memset(events, 0, sizeof(events));
	event_count = 0;
	pthread_mutex_unlock(&event_mutex);
}

/* Runs before the sources tick: the tick's start, and whether the watched
 * source still had a flag set from the tick before. */
static void on_tick(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	pthread_mutex_lock(&event_mutex);
	obs_source_t *source = watched;
	pthread_mutex_unlock(&event_mutex);
	if (source) {
		if (source->async_rendered || source->deinterlace_rendered)
			os_atomic_inc_long(&rendered_at_tick_start);
		record("tick", NULL, seconds, false, false, false);
	}
	os_atomic_inc_long(&ticks);
}

/* Waits until n more ticks have begun: the tick callbacks run before the
 * sources tick, so every source has then been ticked at least once since
 * the call. */
static void wait_ticks(long n)
{
	long start = os_atomic_load_long(&ticks);
	for (int ms = 0; os_atomic_load_long(&ticks) < start + n + 1; ms++) {
		assert_true(ms < WAIT_MS);
		os_sleep_ms(1);
	}
}

static const char *type_name(void *unused)
{
	(void)unused;
	return "video tick entry";
}

/* The source's data is the source itself, so a callback names its source. */
static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void *no_data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return NULL;
}

static void source_destroy(void *data)
{
	(void)data;
}

static void source_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static uint32_t source_size(void *data)
{
	(void)data;
	return 4;
}

static void on_show(void *data)
{
	obs_source_t *source = data;
	record("show", data, 0.0f, false, false, false);
	if (os_atomic_load_bool(&raise_activate_on_show))
		os_atomic_set_long(&source->activate_refs, 1);
}

static void on_hide(void *data)
{
	obs_source_t *source = data;
	record("hide", data, 0.0f, false, false, false);
	if (os_atomic_load_bool(&drop_activate_on_hide))
		os_atomic_set_long(&source->activate_refs, 0);
}

static void on_activate(void *data)
{
	record("activate", data, 0.0f, false, false, false);
}

static void on_deactivate(void *data)
{
	record("deactivate", data, 0.0f, false, false, false);
}

/* Whether the source's filter_texrender can be begun (it was not rendered
 * since its last reset); renders into it, so it stays taken until the next
 * reset. */
static bool take_texrender(obs_source_t *source)
{
	bool free_now = false;
	obs_enter_graphics();
	if (gs_texrender_begin(source->filter_texrender, 4, 4)) {
		free_now = true;
		gs_texrender_end(source->filter_texrender);
	}
	obs_leave_graphics();
	return free_now;
}

static void on_video_tick(void *data, float seconds)
{
	obs_source_t *source = data;
	bool texrender_free =
		os_atomic_load_bool(&render_texrender) && source->filter_texrender ? take_texrender(source) : false;
	record("video_tick", data, seconds, source->async_rendered, source->deinterlace_rendered, texrender_free);
	if (os_atomic_load_bool(&set_rendered)) {
		source->async_rendered = true;
		source->deinterlace_rendered = true;
	}
	pthread_mutex_lock(&event_mutex);
	gs_texrender_t *texrender = pending_texrender;
	pending_texrender = NULL;
	pthread_mutex_unlock(&event_mutex);
	if (texrender)
		source->filter_texrender = texrender;
}

static int group_setup(void **state)
{
	(void)state;
	assert_int_equal(pthread_mutex_init(&event_mutex, NULL), 0);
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
	struct obs_source_info full = {
		.id = FULL_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = type_name,
		.create = source_create,
		.destroy = source_destroy,
		.video_render = source_render,
		.get_width = source_size,
		.get_height = source_size,
		.video_tick = on_video_tick,
		.activate = on_activate,
		.deactivate = on_deactivate,
		.show = on_show,
		.hide = on_hide,
	};
	struct obs_source_info no_data = full;
	no_data.id = NO_DATA_ID;
	no_data.create = no_data_create;
	obs_register_source(&full);
	obs_register_source(&no_data);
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
	pthread_mutex_destroy(&event_mutex);
	return 0;
}

static bool skip_without_core(void)
{
	if (!obs_up) {
		skip();
		return true;
	}
	return false;
}

static obs_source_t *make(const char *id)
{
	os_atomic_set_bool(&set_rendered, false);
	os_atomic_set_bool(&raise_activate_on_show, false);
	os_atomic_set_bool(&drop_activate_on_hide, false);
	os_atomic_set_bool(&render_texrender, false);
	os_atomic_set_long(&rendered_at_tick_start, 0);
	obs_source_t *source = obs_source_create_private(id, "source", NULL);
	assert_non_null(source);
	assert_ptr_equal(source->context.data, strcmp(id, NO_DATA_ID) == 0 ? NULL : source);
	wait_ticks(2);
	pthread_mutex_lock(&event_mutex);
	watched = source;
	pthread_mutex_unlock(&event_mutex);
	wait_ticks(1);
	reset_events();
	return source;
}

static void free_source(obs_source_t *source)
{
	os_atomic_set_bool(&set_rendered, false);
	os_atomic_set_bool(&raise_activate_on_show, false);
	os_atomic_set_bool(&drop_activate_on_hide, false);
	os_atomic_set_bool(&render_texrender, false);
	os_atomic_set_long(&source->show_refs, 0);
	os_atomic_set_long(&source->activate_refs, 0);
	wait_ticks(2);
	pthread_mutex_lock(&event_mutex);
	watched = NULL;
	pthread_mutex_unlock(&event_mutex);
	wait_ticks(1);
	obs_source_release(source);
	obs_wait_for_destroy_queue();
	reset_events();
}

/* Waits until `n` events are recorded. */
static void wait_events(size_t n)
{
	for (int ms = 0; recorded() < n; ms++) {
		if (ms >= WAIT_MS)
			fail_msg("waited %d ms for %zu events, have %zu", WAIT_MS, n, recorded());
		os_sleep_ms(1);
	}
}

/* A snapshot of the first `n` events, taken under the lock. */
static size_t snapshot(struct event *out, size_t n)
{
	pthread_mutex_lock(&event_mutex);
	size_t count = event_count < n ? event_count : n;
	memcpy(out, events, count * sizeof(*out));
	pthread_mutex_unlock(&event_mutex);
	return count;
}

static size_t count_of(const struct event *list, size_t n, const char *what)
{
	size_t count = 0;
	for (size_t i = 0; i < n; i++)
		count += strcmp(list[i].what, what) == 0;
	return count;
}

/* Once a tick, with the source's data and the tick's seconds. */
static void plugin_tick_once_a_tick_with_data_and_seconds(void **state)
{
	(void)state;
	if (skip_without_core())
		return;
	obs_source_t *source = make(FULL_ID);

	wait_events(20);
	struct event list[20];
	size_t n = snapshot(list, 20);
	/* Between two tick starts, exactly one video_tick. */
	size_t first = 0;
	while (first < n && strcmp(list[first].what, "tick") != 0)
		first++;
	size_t since_tick = 0;
	size_t calls = 0;
	for (size_t i = first + 1; i < n; i++) {
		if (strcmp(list[i].what, "tick") == 0) {
			assert_int_equal(since_tick, 1);
			since_tick = 0;
			continue;
		}
		assert_string_equal(list[i].what, "video_tick");
		assert_ptr_equal(list[i].data, source);
		assert_true(list[i].seconds > 0.0f);
		assert_true(list[i].seconds < 1.0f);
		since_tick++;
		calls++;
	}
	assert_true(calls >= 5);

	free_source(source);
}

/* A source whose create returned NULL gets no video_tick. */
static void plugin_tick_skipped_without_data(void **state)
{
	(void)state;
	if (skip_without_core())
		return;
	obs_source_t *source = make(NO_DATA_ID);

	wait_ticks(5);
	struct event list[MAX_EVENTS];
	size_t n = snapshot(list, MAX_EVENTS);
	assert_true(count_of(list, n, "tick") >= 5);
	assert_int_equal(count_of(list, n, "video_tick"), 0);

	free_source(source);
}

/* The flags the callback sets are cleared after it, in the same tick. */
static void rendered_flags_cleared_after_plugin_tick(void **state)
{
	(void)state;
	if (skip_without_core())
		return;
	obs_source_t *source = make(FULL_ID);

	os_atomic_set_bool(&set_rendered, true);
	wait_ticks(1);
	reset_events();
	os_atomic_set_long(&rendered_at_tick_start, 0);
	wait_events(20);
	os_atomic_set_bool(&set_rendered, false);
	struct event list[20];
	size_t n = snapshot(list, 20);
	size_t calls = 0;
	for (size_t i = 0; i < n; i++) {
		if (strcmp(list[i].what, "video_tick") != 0)
			continue;
		assert_false(list[i].async_rendered);
		assert_false(list[i].deinterlace_rendered);
		calls++;
	}
	assert_true(calls >= 5);
	assert_int_equal(os_atomic_load_long(&rendered_at_tick_start), 0);

	free_source(source);
}

/* The index of the first `what` at or after `from`, or n. */
static size_t find(const struct event *list, size_t n, size_t from, const char *what)
{
	while (from < n && strcmp(list[from].what, what) != 0)
		from++;
	return from;
}

/* Waits until the video thread records `what` for `data`. The event lock
 * orders this thread after it; a poll of the source's own flags, which the
 * video thread writes without a lock, does not (#7020). */
static void wait_for(const char *what, const void *data)
{
	static struct event list[MAX_EVENTS];
	for (int ms = 0;; ms++) {
		size_t n = snapshot(list, MAX_EVENTS);
		for (size_t i = find(list, n, 0, what); i < n; i = find(list, n, i + 1, what)) {
			if (list[i].data == data)
				return;
		}
		assert_true(ms < WAIT_MS);
		os_sleep_ms(1);
	}
}

/* A show callback that raises the activate count activates the source in
 * the same tick, before the plugin's video_tick; a hide callback that drops
 * it deactivates the source in the same tick. */
static void activate_count_loaded_after_show_edge(void **state)
{
	(void)state;
	if (skip_without_core())
		return;
	obs_source_t *source = make(FULL_ID);

	os_atomic_set_bool(&raise_activate_on_show, true);
	os_atomic_set_long(&source->show_refs, 1);
	wait_for("activate", source);
	wait_ticks(1);
	struct event list[MAX_EVENTS];
	size_t n = snapshot(list, MAX_EVENTS);
	size_t show = find(list, n, 0, "show");
	assert_true(show < n);
	assert_true(show + 2 < n);
	assert_string_equal(list[show + 1].what, "activate");
	assert_ptr_equal(list[show + 1].data, source);
	assert_string_equal(list[show + 2].what, "video_tick");
	assert_true(source->showing);
	assert_true(source->active);

	os_atomic_set_bool(&raise_activate_on_show, false);
	os_atomic_set_bool(&drop_activate_on_hide, true);
	reset_events();
	os_atomic_set_long(&source->show_refs, 0);
	wait_for("deactivate", source);
	wait_ticks(1);
	n = snapshot(list, MAX_EVENTS);
	size_t hide = find(list, n, 0, "hide");
	assert_true(hide < n);
	assert_true(hide + 2 < n);
	assert_string_equal(list[hide + 1].what, "deactivate");
	assert_string_equal(list[hide + 2].what, "video_tick");
	assert_false(source->showing);
	assert_false(source->active);

	free_source(source);
}

/* filter_texrender is reset every tick before the plugin's video_tick: the
 * callback finds it free each time, though it rendered into it in the tick
 * before. */
static void filter_texrender_reset_every_tick(void **state)
{
	(void)state;
	if (skip_without_core())
		return;
	obs_source_t *source = make(FULL_ID);

	obs_enter_graphics();
	gs_texrender_t *texrender = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	obs_leave_graphics();
	assert_non_null(texrender);
	/* Rendered once: without a reset it cannot be begun again. */
	obs_enter_graphics();
	assert_true(gs_texrender_begin(texrender, 4, 4));
	gs_texrender_end(texrender);
	assert_false(gs_texrender_begin(texrender, 4, 4));
	obs_leave_graphics();

	pthread_mutex_lock(&event_mutex);
	pending_texrender = texrender;
	pthread_mutex_unlock(&event_mutex);
	os_atomic_set_bool(&render_texrender, true);
	for (int ms = 0;; ms++) {
		pthread_mutex_lock(&event_mutex);
		bool installed = !pending_texrender;
		pthread_mutex_unlock(&event_mutex);
		if (installed)
			break;
		assert_true(ms < WAIT_MS);
		os_sleep_ms(1);
	}
	wait_ticks(1);
	reset_events();
	wait_events(20);
	os_atomic_set_bool(&render_texrender, false);
	struct event list[20];
	size_t n = snapshot(list, 20);
	size_t calls = 0;
	for (size_t i = 0; i < n; i++) {
		if (strcmp(list[i].what, "video_tick") != 0)
			continue;
		assert_true(list[i].texrender_free);
		calls++;
	}
	assert_true(calls >= 5);

	/* The source's destroy frees filter_texrender. */
	free_source(source);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(plugin_tick_once_a_tick_with_data_and_seconds),
		cmocka_unit_test(plugin_tick_skipped_without_data),
		cmocka_unit_test(rendered_flags_cleared_after_plugin_tick),
		cmocka_unit_test(activate_count_loaded_after_show_edge),
		cmocka_unit_test(filter_texrender_reset_every_tick),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
