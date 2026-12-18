/* Characterization of update_transforms_and_prune_sources()
 * (libobs/obs-scenes-update-transforms.c.h, #7178), the walk that
 * scene_video_render() runs on every frame under a top-level scene's video
 * lock, on real libobs with core video, driven by the render thread itself:
 * the scene under test is the source of output channel 0, so the main view
 * renders it on every frame.
 *
 * - an item whose source was removed leaves the scene on the next render
 *   ("item_remove"), and once the walk is over its reference is released,
 *   so a source nothing else holds is destroyed; nothing happens while no
 *   render runs;
 * - a group whose child's source changed size, or whose child's source was
 *   removed, is resized to its remaining children;
 * - a group nested in a group (the API allows it; the frontend does not)
 *   is walked under its own scene's video lock: while the test holds it,
 *   the change waits, and the walk that resumes resizes it;
 * - a scene with nothing to change does no work: no item_transform signal
 *   frame after frame.
 *
 * test_scene_transform_update_walk and test_scene_prune_sources cover the
 * same walk through obs_scene_prune_sources(), without a render. A tick
 * callback counts frames: two of its calls bracket at least one complete
 * render. Without a display or OpenGL the cases skip. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs-internal.h>
#include <obs-scene.h>
#include <util/platform.h>

#define SIZE_ID "test_scene_update_transforms_size"
/* Frames that let any pending walk run: two renders at least. */
#define SETTLE_FRAMES 4
/* Frames an unchanged scene is watched for. */
#define IDLE_FRAMES 8
/* How long the test holds a group's lock while frames would render. */
#define HOLD_MS 200

static bool obs_up;

/* ------------------------------------------------------------------------ */
/* A source whose size the case sets                                        */

struct size_source {
	volatile long width;
	volatile long height;
};

static const char *size_name(void *unused)
{
	(void)unused;
	return "size source";
}

static void *size_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	struct size_source *s = bzalloc(sizeof(*s));
	s->width = 16;
	s->height = 16;
	return s;
}

static void size_destroy(void *data)
{
	bfree(data);
}

static uint32_t size_width(void *data)
{
	return (uint32_t)os_atomic_load_long(&((struct size_source *)data)->width);
}

static uint32_t size_height(void *data)
{
	return (uint32_t)os_atomic_load_long(&((struct size_source *)data)->height);
}

static void size_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static void register_sources(void)
{
	struct obs_source_info info = {
		.id = SIZE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = size_name,
		.create = size_create,
		.destroy = size_destroy,
		.get_width = size_width,
		.get_height = size_height,
		.video_render = size_render,
	};
	obs_register_source(&info);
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
	volatile long transforms;
	volatile long removes;
};

static void on_item_transform(void *param, calldata_t *cd)
{
	(void)cd;
	os_atomic_inc_long(&((struct fixture *)param)->transforms);
}

static void on_item_remove(void *param, calldata_t *cd)
{
	(void)cd;
	os_atomic_inc_long(&((struct fixture *)param)->removes);
}

static void watch_scene(struct fixture *fx, obs_scene_t *scene)
{
	signal_handler_t *sh = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_connect(sh, "item_transform", on_item_transform, fx);
	signal_handler_connect(sh, "item_remove", on_item_remove, fx);
}

static void unwatch_scene(struct fixture *fx, obs_scene_t *scene)
{
	signal_handler_t *sh = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_disconnect(sh, "item_transform", on_item_transform, fx);
	signal_handler_disconnect(sh, "item_remove", on_item_remove, fx);
}

static int fixture_setup(void **state)
{
	if (!obs_up) {
		*state = NULL;
		return 0;
	}
	struct fixture *fx = bzalloc(sizeof(*fx));
	*state = fx;
	fx->scene = obs_scene_create("update transforms scene");
	if (!fx->scene)
		return -1;
	watch_scene(fx, fx->scene);
	return 0;
}

static int fixture_teardown(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		return 0;
	if (fx->on_channel)
		obs_set_output_source(0, NULL);
	unwatch_scene(fx, fx->scene);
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

static obs_source_t *create_size_source(const char *name, struct size_source **data)
{
	obs_source_t *source = obs_source_create(SIZE_ID, name, NULL, NULL);
	if (!source) {
		fprintf(stderr, "could not create the %s source\n", SIZE_ID);
		fail();
	}
	*data = obs_obj_get_data(source);
	return source;
}

/* An item of a new size source in `scene` at (x, 0); the source's only
 * reference left is the item's. */
static obs_sceneitem_t *add_size_item(obs_scene_t *scene, const char *name, float x, struct size_source **data)
{
	obs_source_t *source = create_size_source(name, data);
	obs_sceneitem_t *item = obs_scene_add(scene, source);
	assert_non_null(item);
	struct vec2 pos = {x, 0.0f};
	obs_sceneitem_set_pos(item, &pos);
	obs_source_release(source);
	return item;
}

static obs_sceneitem_t *add_group(obs_scene_t *scene, const char *name)
{
	obs_sceneitem_t *group = obs_scene_add_group2(scene, name, false);
	if (!group) {
		fprintf(stderr, "could not create the group %s\n", name);
		fail();
	}
	return group;
}

static uint32_t group_width(obs_sceneitem_t *group)
{
	return obs_source_get_width(obs_sceneitem_get_source(group));
}

static bool enum_count(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	(void)item;
	(*(size_t *)param)++;
	return true;
}

static size_t item_count(obs_scene_t *scene)
{
	size_t count = 0;
	obs_scene_enum_items(scene, enum_count, &count);
	return count;
}

static void on_destroy(void *param, calldata_t *cd)
{
	(void)cd;
	os_atomic_set_bool((volatile bool *)param, true);
}

/* ------------------------------------------------------------------------ */

static void unchanged_scene_does_no_work(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	struct size_source *a, *b;
	add_size_item(fx->scene, "idle a", 0.0f, &a);
	add_size_item(fx->scene, "idle b", 32.0f, &b);
	render_scene(fx);

	os_atomic_set_long(&fx->transforms, 0);
	wait_frames(IDLE_FRAMES);
	assert_int_equal(os_atomic_load_long(&fx->transforms), 0);
	assert_int_equal(os_atomic_load_long(&fx->removes), 0);
	assert_int_equal(item_count(fx->scene), 2);

	/* A new size is seen by the next render, once. */
	os_atomic_set_long(&b->width, 24);
	wait_frames(SETTLE_FRAMES);
	assert_int_equal(os_atomic_load_long(&fx->transforms), 1);
	os_atomic_set_long(&fx->transforms, 0);
	wait_frames(IDLE_FRAMES);
	assert_int_equal(os_atomic_load_long(&fx->transforms), 0);
}

static void removed_source_item_leaves_and_is_released(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	struct size_source *a, *b, *c;
	add_size_item(fx->scene, "kept a", 0.0f, &a);
	obs_sceneitem_t *gone = add_size_item(fx->scene, "removed b", 32.0f, &b);
	add_size_item(fx->scene, "kept c", 64.0f, &c);

	obs_source_t *source = obs_sceneitem_get_source(gone);
	volatile bool destroyed = false;
	signal_handler_connect(obs_source_get_signal_handler(source), "destroy", on_destroy, (void *)&destroyed);

	/* No render, no walk: the item stays. */
	obs_source_remove(source);
	wait_frames(SETTLE_FRAMES);
	assert_int_equal(item_count(fx->scene), 3);
	assert_int_equal(os_atomic_load_long(&fx->removes), 0);
	assert_false(os_atomic_load_bool(&destroyed));

	render_scene(fx);
	assert_int_equal(os_atomic_load_long(&fx->removes), 1);
	assert_int_equal(item_count(fx->scene), 2);
	assert_null(obs_scene_find_source(fx->scene, "removed b"));
	assert_non_null(obs_scene_find_source(fx->scene, "kept a"));
	assert_non_null(obs_scene_find_source(fx->scene, "kept c"));

	/* The walk's release dropped the source's last reference. */
	obs_wait_for_destroy_queue();
	assert_true(os_atomic_load_bool(&destroyed));
}

static void group_child_resize_resizes_group(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	obs_sceneitem_t *group = add_group(fx->scene, "resize group");
	obs_scene_t *group_scene = obs_sceneitem_group_get_scene(group);
	struct size_source *child;
	add_size_item(group_scene, "resize child", 0.0f, &child);
	render_scene(fx);
	assert_int_equal(group_width(group), 16);

	os_atomic_set_long(&child->width, 40);
	wait_frames(SETTLE_FRAMES);
	assert_int_equal(group_width(group), 40);
}

static void group_child_removed_resizes_group(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	obs_sceneitem_t *group = add_group(fx->scene, "prune group");
	obs_scene_t *group_scene = obs_sceneitem_group_get_scene(group);
	struct size_source *a, *b;
	add_size_item(group_scene, "prune kept", 0.0f, &a);
	obs_sceneitem_t *far = add_size_item(group_scene, "prune far", 100.0f, &b);
	render_scene(fx);
	assert_int_equal(group_width(group), 116);

	obs_source_remove(obs_sceneitem_get_source(far));
	wait_frames(SETTLE_FRAMES);
	assert_int_equal(item_count(group_scene), 1);
	assert_int_equal(group_width(group), 16);
}

static void nested_group_walks_under_its_own_lock(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		skip();

	obs_sceneitem_t *outer = add_group(fx->scene, "outer group");
	obs_scene_t *outer_scene = obs_sceneitem_group_get_scene(outer);
	obs_sceneitem_t *inner = add_group(outer_scene, "inner group");
	obs_scene_t *inner_scene = obs_sceneitem_group_get_scene(inner);
	struct size_source *leaf;
	add_size_item(inner_scene, "nested leaf", 0.0f, &leaf);
	render_scene(fx);
	assert_int_equal(group_width(inner), 16);
	assert_int_equal(group_width(outer), 16);

	/* Holding the inner group's lock holds the walk at that group. */
	pthread_mutex_lock(&inner_scene->video_mutex);
	os_atomic_set_long(&leaf->width, 40);
	os_sleep_ms(HOLD_MS);
	assert_int_equal(group_width(inner), 16);
	pthread_mutex_unlock(&inner_scene->video_mutex);

	/* The walk that resumes resizes the inner group. (The outer group is
	 * not resized: resize_group() updates the inner group item's
	 * transform itself, so the outer walk finds no change. Not asserted
	 * here.) */
	wait_frames(SETTLE_FRAMES);
	assert_int_equal(group_width(inner), 40);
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
		cmocka_unit_test_setup_teardown(unchanged_scene_does_no_work, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(removed_source_item_leaves_and_is_released, fixture_setup,
						fixture_teardown),
		cmocka_unit_test_setup_teardown(group_child_resize_resizes_group, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(group_child_removed_resizes_group, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(nested_group_walks_under_its_own_lock, fixture_setup, fixture_teardown),
	};
	return cmocka_run_group_tests(tests, render_setup, render_teardown);
}
