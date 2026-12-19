/* Characterization of scene_video_render() (libobs/obs-scenes-video-render.c.h,
 * #7302), the scene and group source types' .video_render, on real libobs
 * with core video, driven by the render thread itself: the scene under test
 * is the source of output channel 0, so the main view renders it on every
 * frame.
 *
 * - every user-visible item renders on every frame, in the scene's list
 *   order, and a reorder is seen by the next frame;
 * - a hidden item does not render; shown again, it renders again;
 * - a hidden item whose hide transition is running still renders (through
 *   the transition) until the transition's video side ends;
 * - the walk holds the scene's video lock: while the test holds it, no item
 *   renders, and the renders resume when it is dropped;
 * - a group renders its visible children, and not its hidden ones;
 * - an item whose source was removed is pruned before the item walk, so it
 *   is never rendered again, and once the walk is over its reference is
 *   released.
 *
 * test_scene_update_transforms covers the prune and transform walk the
 * render runs first. A tick callback counts frames: two of its calls
 * bracket at least one complete render. Without a display or OpenGL the
 * cases skip. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs-internal.h>
#include <obs-scene.h>
#include <util/platform.h>
#include <util/threading.h>

#define MARK_ID "test_scene_video_render_mark"
#define FADE_ID "test_scene_video_render_fade"
/* Frames that let any pending change reach a render: two renders at least. */
#define SETTLE_FRAMES 4
/* Frames a pattern is watched for. */
#define WATCH_FRAMES 6
/* How long the test holds the scene's lock while frames would render. */
#define HOLD_MS 200
/* The longest render log a case reads. */
#define LOG_MAX 256

static bool obs_up;

/* ------------------------------------------------------------------------ */
/* A source that logs its renders                                           */

struct mark_source {
	char tag;
	volatile long renders;
};

static pthread_mutex_t log_mutex = PTHREAD_MUTEX_INITIALIZER;
static char render_log[LOG_MAX];
static size_t render_log_len;

static void log_clear(void)
{
	pthread_mutex_lock(&log_mutex);
	render_log_len = 0;
	pthread_mutex_unlock(&log_mutex);
}

/* A copy of the log, NUL-terminated. */
static void log_read(char *out)
{
	pthread_mutex_lock(&log_mutex);
	memcpy(out, render_log, render_log_len);
	out[render_log_len] = '\0';
	pthread_mutex_unlock(&log_mutex);
}

static const char *mark_name(void *unused)
{
	(void)unused;
	return "mark source";
}

static void *mark_create(obs_data_t *settings, obs_source_t *source)
{
	(void)source;
	struct mark_source *m = bzalloc(sizeof(*m));
	const char *tag = obs_data_get_string(settings, "tag");
	m->tag = tag && *tag ? tag[0] : '?';
	return m;
}

static void mark_destroy(void *data)
{
	bfree(data);
}

static uint32_t mark_size(void *data)
{
	(void)data;
	return 16;
}

/* Runs on the render thread inside the scene's render, its video lock held. */
static void mark_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	struct mark_source *m = data;
	os_atomic_inc_long(&m->renders);
	pthread_mutex_lock(&log_mutex);
	if (render_log_len < LOG_MAX - 1)
		render_log[render_log_len++] = m->tag;
	pthread_mutex_unlock(&log_mutex);
}

static const char *fade_name(void *unused)
{
	(void)unused;
	return "fade";
}

static void *fade_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void fade_destroy(void *data)
{
	(void)data;
}

/* With a callback, the transition renders both its sides (the hidden
 * item's source and nothing) into its textures; it draws nothing itself. */
static void fade_draw(void *data, gs_texture_t *a, gs_texture_t *b, float t, uint32_t cx, uint32_t cy)
{
	(void)data;
	(void)a;
	(void)b;
	(void)t;
	(void)cx;
	(void)cy;
}

static void fade_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	obs_transition_video_render(data, fade_draw);
}

static float mix_a(void *data, float t)
{
	(void)data;
	return 1.0f - t;
}

static float mix_b(void *data, float t)
{
	(void)data;
	return t;
}

/* A transition type registers only with an audio render. */
static bool fade_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
			      size_t channels, size_t sample_rate)
{
	return obs_transition_audio_render(data, ts_out, audio, mixers, channels, sample_rate, mix_a, mix_b);
}

static void register_sources(void)
{
	struct obs_source_info mark = {
		.id = MARK_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = mark_name,
		.create = mark_create,
		.destroy = mark_destroy,
		.get_width = mark_size,
		.get_height = mark_size,
		.video_render = mark_render,
	};
	obs_register_source(&mark);

	struct obs_source_info fade = {
		.id = FADE_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = fade_name,
		.create = fade_create,
		.destroy = fade_destroy,
		.video_render = fade_render,
		.audio_render = fade_audio_render,
	};
	obs_register_source(&fade);
}

/* ------------------------------------------------------------------------ */
/* Frames                                                                    */

static volatile long frames;

static void count_frame(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	os_atomic_inc_long(&frames);
}

/* Wait until the video thread has run `n` more frames. */
static void wait_frames(long n)
{
	const long target = os_atomic_load_long(&frames) + n;
	for (int i = 0; i < 400 && os_atomic_load_long(&frames) < target; i++)
		os_sleep_ms(5);
	if (os_atomic_load_long(&frames) < target) {
		fprintf(stderr, "the video thread stopped ticking\n");
		fail();
	}
}

/* ------------------------------------------------------------------------ */
/* Fixture: a scene on output channel 0, or not yet                         */

struct fixture {
	obs_scene_t *scene;
	bool on_channel;
};

static int fixture_setup(void **state)
{
	if (!obs_up) {
		*state = NULL;
		return 0;
	}
	struct fixture *fx = bzalloc(sizeof(*fx));
	*state = fx;
	fx->scene = obs_scene_create("video render scene");
	if (!fx->scene)
		return -1;
	log_clear();
	return 0;
}

static int fixture_teardown(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		return 0;
	if (fx->on_channel)
		obs_set_output_source(0, NULL);
	obs_source_remove(obs_scene_get_source(fx->scene));
	obs_scene_release(fx->scene);
	obs_wait_for_destroy_queue();
	bfree(fx);
	return 0;
}

static void render_scene(struct fixture *fx)
{
	obs_set_output_source(0, obs_scene_get_source(fx->scene));
	fx->on_channel = true;
	wait_frames(SETTLE_FRAMES);
}

/* An item of a new mark source tagged `tag` in `scene`; the source's only
 * reference left is the item's. */
static obs_sceneitem_t *add_mark(obs_scene_t *scene, char tag, struct mark_source **data)
{
	char name[32];
	char tag_str[2] = {tag, '\0'};
	snprintf(name, sizeof(name), "mark %c", tag);

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "tag", tag_str);
	obs_source_t *source = obs_source_create(MARK_ID, name, settings, NULL);
	obs_data_release(settings);
	if (!source) {
		fprintf(stderr, "could not create the %s source\n", MARK_ID);
		fail();
	}
	*data = obs_obj_get_data(source);
	obs_sceneitem_t *item = obs_scene_add(scene, source);
	assert_non_null(item);
	obs_source_release(source);
	return item;
}

/* The renders of the next frames, from a frame boundary on: the log is
 * cleared, then the first partial frame is waited out. */
static void watch(char *out)
{
	wait_frames(1);
	log_clear();
	wait_frames(WATCH_FRAMES);
	log_read(out);
}

/* `log` is whole repeats of `pattern`, at least `min` of them, from a frame
 * boundary: the first and the last frame of the watch may be cut. */
static void assert_repeats(const char *log, const char *pattern, size_t min)
{
	const size_t n = strlen(pattern);
	const size_t len = strlen(log);
	const char *start = strstr(log, pattern);
	if (!start) {
		fprintf(stderr, "render log \"%s\" has no \"%s\"\n", log, pattern);
		fail();
	}
	size_t whole = 0;
	for (const char *p = start; (size_t)(p - log) + n <= len; p += n) {
		if (strncmp(p, pattern, n) != 0)
			break;
		whole++;
	}
	if (whole < min) {
		fprintf(stderr, "render log \"%s\" repeats \"%s\" %zu times, want %zu\n", log, pattern, whole, min);
		fail();
	}
	/* Nothing but the pattern's own letters, in its order, anywhere. */
	for (size_t i = 0; i + 1 < len; i++) {
		const char *at = strchr(pattern, log[i]);
		if (!at) {
			fprintf(stderr, "render log \"%s\" has '%c', not in \"%s\"\n", log, log[i], pattern);
			fail();
		}
		const size_t k = (size_t)(at - pattern);
		if (log[i + 1] != pattern[(k + 1) % n]) {
			fprintf(stderr, "render log \"%s\" breaks the order \"%s\" at %zu\n", log, pattern, i);
			fail();
		}
	}
}

static void on_destroy(void *param, calldata_t *cd)
{
	(void)cd;
	os_atomic_set_bool((volatile bool *)param, true);
}

/* ------------------------------------------------------------------------ */

static void visible_items_render_in_list_order(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	struct mark_source *a, *b, *c;
	add_mark(fx->scene, 'a', &a);
	obs_sceneitem_t *b_item = add_mark(fx->scene, 'b', &b);
	add_mark(fx->scene, 'c', &c);
	render_scene(fx);

	char log[LOG_MAX];
	watch(log);
	assert_repeats(log, "abc", 3);

	/* b to the top of the list: the next frames render it last. */
	obs_sceneitem_set_order(b_item, OBS_ORDER_MOVE_TOP);
	wait_frames(SETTLE_FRAMES);
	watch(log);
	assert_repeats(log, "acb", 3);
}

static void hidden_item_does_not_render(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	struct mark_source *a, *b, *c;
	add_mark(fx->scene, 'a', &a);
	obs_sceneitem_t *b_item = add_mark(fx->scene, 'b', &b);
	add_mark(fx->scene, 'c', &c);
	obs_sceneitem_set_visible(b_item, false);
	render_scene(fx);

	char log[LOG_MAX];
	watch(log);
	assert_repeats(log, "ac", 3);
	assert_null(strchr(log, 'b'));

	obs_sceneitem_set_visible(b_item, true);
	wait_frames(SETTLE_FRAMES);
	watch(log);
	assert_repeats(log, "abc", 3);
}

static void hide_transition_renders_until_it_ends(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	struct mark_source *a, *b;
	add_mark(fx->scene, 'a', &a);
	obs_sceneitem_t *b_item = add_mark(fx->scene, 'b', &b);

	obs_source_t *fade = obs_source_create_private(FADE_ID, "video render fade", NULL);
	assert_non_null(fade);
	obs_sceneitem_set_transition(b_item, false, fade);
	/* Long enough to watch frames during it, short enough to wait out. */
	obs_sceneitem_set_transition_duration(b_item, false, 1000);
	render_scene(fx);

	obs_sceneitem_set_visible(b_item, false);
	assert_false(obs_sceneitem_visible(b_item));

	/* While it runs, the hidden item renders through its transition. */
	char log[LOG_MAX];
	watch(log);
	assert_true(obs_transition_is_active(fade));
	assert_repeats(log, "ab", 3);

	/* Once its video side ends, the item's source renders no more. (Wait
	 * on the video flag: obs_transition_is_active() also counts the audio
	 * side, which here stayed on for seconds longer.) */
	for (int i = 0; i < 600 && os_atomic_load_bool(&fade->transitioning_video); i++)
		os_sleep_ms(5);
	assert_false(os_atomic_load_bool(&fade->transitioning_video));
	wait_frames(SETTLE_FRAMES);
	watch(log);
	assert_repeats(log, "a", 3);
	assert_null(strchr(log, 'b'));

	obs_sceneitem_set_transition(b_item, false, NULL);
	obs_source_release(fade);
}

static void walk_holds_the_scene_video_lock(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	struct mark_source *a;
	add_mark(fx->scene, 'a', &a);
	render_scene(fx);
	assert_true(os_atomic_load_long(&a->renders) > 0);

	/* At most one render that took the lock first can finish. */
	pthread_mutex_lock(&fx->scene->video_mutex);
	const long held = os_atomic_load_long(&a->renders);
	os_sleep_ms(HOLD_MS);
	const long after_hold = os_atomic_load_long(&a->renders);
	pthread_mutex_unlock(&fx->scene->video_mutex);
	assert_true(after_hold - held <= 1);

	wait_frames(SETTLE_FRAMES);
	assert_true(os_atomic_load_long(&a->renders) >= after_hold + 2);
}

static void group_renders_its_visible_children(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	struct mark_source *a, *g1, *g2, *z;
	add_mark(fx->scene, 'a', &a);
	obs_sceneitem_t *group = obs_scene_add_group2(fx->scene, "video render group", false);
	assert_non_null(group);
	obs_scene_t *group_scene = obs_sceneitem_group_get_scene(group);
	add_mark(group_scene, 'x', &g1);
	obs_sceneitem_t *y_item = add_mark(group_scene, 'y', &g2);
	add_mark(fx->scene, 'z', &z);
	render_scene(fx);

	char log[LOG_MAX];
	watch(log);
	assert_repeats(log, "axyz", 3);

	obs_sceneitem_set_visible(y_item, false);
	wait_frames(SETTLE_FRAMES);
	watch(log);
	assert_repeats(log, "axz", 3);
	assert_null(strchr(log, 'y'));
}

static void removed_source_item_is_pruned_and_released(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	struct mark_source *a, *b, *c;
	add_mark(fx->scene, 'a', &a);
	obs_sceneitem_t *gone = add_mark(fx->scene, 'b', &b);
	add_mark(fx->scene, 'c', &c);
	render_scene(fx);

	obs_source_t *source = obs_sceneitem_get_source(gone);
	volatile bool destroyed = false;
	signal_handler_connect(obs_source_get_signal_handler(source), "destroy", on_destroy, (void *)&destroyed);

	obs_source_remove(source);
	wait_frames(SETTLE_FRAMES);
	char log[LOG_MAX];
	watch(log);
	assert_repeats(log, "ac", 3);
	assert_null(strchr(log, 'b'));
	assert_null(obs_scene_find_source(fx->scene, "mark b"));

	/* The render's release dropped the source's last reference. */
	obs_wait_for_destroy_queue();
	assert_true(os_atomic_load_bool(&destroyed));
}

/* ------------------------------------------------------------------------ */

static int render_setup(void **state)
{
	(void)state;
	/* obs_startup() and core video need a display on Linux (run under
	 * xvfb-run); the cases skip without one. */
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	struct obs_video_info ovi = {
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
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	register_sources();
	obs_add_tick_callback(count_frame, NULL);
	return 0;
}

static int render_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_remove_tick_callback(count_frame, NULL);
		obs_shutdown();
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(visible_items_render_in_list_order, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(hidden_item_does_not_render, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(hide_transition_renders_until_it_ends, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(walk_holds_the_scene_video_lock, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(group_renders_its_visible_children, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(removed_source_item_is_pruned_and_released, fixture_setup,
						fixture_teardown),
	};
	return cmocka_run_group_tests(tests, render_setup, render_teardown);
}
