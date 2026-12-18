/* Characterization of scene_video_tick() (libobs/obs-scene-video-tick.c.h,
 * #7164), the .video_tick of the scene and the group source types, on real
 * libobs with core video and audio:
 *
 * - each tick resets every item's item_render texrender under the scene's
 *   video lock, so a texture-rendered item renders again the next frame;
 * - when the scene's source is not active (only showing: the Studio Mode
 *   preview, a projector, the multiview), the tick applies every item's
 *   queued audio actions with no buffer, so a hide or show queued for an
 *   item whose source has audio takes effect;
 * - when the scene's source is active the tick leaves them queued for the
 *   audio thread, which only renders the output channels' trees.
 *
 * obs_source_video_tick() is hidden from tests, so the cases drive the
 * tick through the real video thread and count frames with a tick
 * callback, which runs on that thread before the sources tick: two calls of
 * the callback bracket at least one complete tick of every source. The
 * texrender cases plant a texrender on an item of a scene nothing renders
 * (only render_item() would create, destroy or render one), and render it
 * from the tick callback on the video thread, in the graphics context:
 * gs_texrender_begin() only succeeds again when the scene's tick reset it.
 *
 * Every case runs for an item of a scene and for an item of a group's own
 * scene (the group type's tick). Without a display or OpenGL the cases
 * skip. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs-internal.h>
#include <obs-scene.h>
#include <util/platform.h>

#define AV_ID "test_scene_video_tick_av"
#define VIDEO_ID "test_scene_video_tick_video"
/* Frames to wait for at most: ~2 s at 30 fps. */
#define MAX_FRAMES 60
/* Frames an active scene's actions must stay queued for. */
#define HOLD_FRAMES 6
/* Frames the texrender probe renders across. */
#define PROBE_FRAMES 6

static bool obs_up;

/* ------------------------------------------------------------------------ */
/* Source that counts its show and hide callbacks                            */

struct counter {
	volatile long shown;
	volatile long hidden;
};

static const char *counter_name(void *unused)
{
	(void)unused;
	return "counter";
}

static void *counter_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return bzalloc(sizeof(struct counter));
}

static void counter_destroy(void *data)
{
	bfree(data);
}

static void counter_show(void *data)
{
	os_atomic_inc_long(&((struct counter *)data)->shown);
}

static void counter_hide(void *data)
{
	os_atomic_inc_long(&((struct counter *)data)->hidden);
}

static uint32_t counter_size(void *data)
{
	(void)data;
	return 16;
}

static void counter_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static void register_sources(void)
{
	struct obs_source_info info = {
		.id = AV_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_AUDIO,
		.get_name = counter_name,
		.create = counter_create,
		.destroy = counter_destroy,
		.show = counter_show,
		.hide = counter_hide,
		.get_width = counter_size,
		.get_height = counter_size,
		.video_render = counter_render,
	};
	obs_register_source(&info);

	info.id = VIDEO_ID;
	info.output_flags = OBS_SOURCE_VIDEO;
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
/* Fixture: a scene, the scene the item under test is in (the scene itself  */
/* or a group's), and the source of that item                               */

struct fixture {
	obs_scene_t *scene;
	obs_scene_t *owner;
	obs_sceneitem_t *group;
	obs_source_t *source;
	struct counter *count;
	bool showing;
	bool active;
};

static int fixture_setup(void **state)
{
	if (!obs_up) {
		*state = NULL;
		return 0;
	}
	struct fixture *fx = bzalloc(sizeof(*fx));
	*state = fx;
	fx->scene = obs_scene_create("video tick scene");
	return fx->scene ? 0 : -1;
}

static int fixture_teardown(void **state)
{
	struct fixture *fx = *state;
	if (!fx)
		return 0;
	if (fx->active)
		obs_source_dec_active(obs_scene_get_source(fx->scene));
	if (fx->showing)
		obs_source_dec_showing(obs_scene_get_source(fx->scene));
	obs_source_remove(obs_scene_get_source(fx->scene));
	obs_scene_release(fx->scene);
	obs_source_release(fx->source);
	obs_wait_for_destroy_queue();
	bfree(fx);
	return 0;
}

static void create_source(struct fixture *fx, const char *id)
{
	fx->source = obs_source_create(id, "video tick source", NULL, NULL);
	if (!fx->source) {
		fprintf(stderr, "could not create the %s source\n", id);
		fail();
	}
	fx->count = obs_obj_get_data(fx->source);
}

/* The scene items go in: the scene, or a group's own scene in it. */
static void choose_owner(struct fixture *fx, bool in_group)
{
	fx->owner = fx->scene;
	if (!in_group)
		return;
	fx->group = obs_scene_add_group2(fx->scene, "video tick group", false);
	if (!fx->group) {
		fprintf(stderr, "could not create the group\n");
		fail();
	}
	fx->owner = obs_sceneitem_group_get_scene(fx->group);
	assert_non_null(fx->owner);
	/* The group type's tick, not the scene's, walks this scene. */
	assert_true(obs_scene_get_source(fx->owner)->info.video_tick ==
		    obs_scene_get_source(fx->scene)->info.video_tick);
	assert_string_equal(obs_source_get_id(obs_scene_get_source(fx->owner)), "group");
}

/* What the frontend does for the Studio Mode preview. */
static void show_scene(struct fixture *fx)
{
	obs_source_inc_showing(obs_scene_get_source(fx->scene));
	fx->showing = true;
}

/* Active without being on an output channel, so the audio thread never
 * renders the scene: only the tick could apply its actions. */
static void activate_scene(struct fixture *fx)
{
	obs_source_inc_active(obs_scene_get_source(fx->scene));
	fx->active = true;
}

static void deactivate_scene(struct fixture *fx)
{
	obs_source_dec_active(obs_scene_get_source(fx->scene));
	fx->active = false;
}

static size_t queued_actions(obs_sceneitem_t *item)
{
	pthread_mutex_lock(&item->actions_mutex);
	size_t num = item->audio_actions.num;
	pthread_mutex_unlock(&item->actions_mutex);
	return num;
}

/* The item's applied visibility, its queue and the source's callbacks. */
static void check_item(struct fixture *fx, obs_sceneitem_t *item, bool visible, size_t queued, long shown, long hidden,
		       const char *when)
{
	const bool v = os_atomic_load_bool(&item->visible);
	const size_t q = queued_actions(item);
	const long s = os_atomic_load_long(&fx->count->shown);
	const long h = os_atomic_load_long(&fx->count->hidden);
	if (v != visible || q != queued || s != shown || h != hidden) {
		fprintf(stderr, "%s: visible=%d queued=%zu show=%ld hide=%ld, expected %d/%zu/%ld/%ld\n", when, v, q, s,
			h, visible, queued, shown, hidden);
		fail();
	}
}

/* Wait for the queue to drain, then for a callback that should not come. */
static void settle(obs_sceneitem_t *item)
{
	for (int i = 0; i < MAX_FRAMES && queued_actions(item); i++)
		wait_frames(1);
	wait_frames(2);
}

/* ------------------------------------------------------------------------ */
/* Audio actions                                                             */

/* An item whose source has audio, added to a scene that is only showing:
 * adding it queues a show, which the tick applies; hiding and showing it
 * again queue a hide and a show, which the tick applies. */
static void inactive_applies(struct fixture *fx, bool in_group)
{
	create_source(fx, AV_ID);
	choose_owner(fx, in_group);
	obs_sceneitem_t *item = obs_scene_add(fx->owner, fx->source);
	show_scene(fx);
	settle(item);
	check_item(fx, item, true, 0, 1, 0, "showing");
	assert_false(obs_source_active(obs_scene_get_source(fx->owner)));

	obs_sceneitem_set_visible(item, false);
	assert_false(obs_sceneitem_visible(item));
	settle(item);
	check_item(fx, item, false, 0, 1, 1, "after hiding it");

	obs_sceneitem_set_visible(item, true);
	settle(item);
	check_item(fx, item, true, 0, 2, 1, "after showing it again");
}

static void scene_inactive_applies(void **state)
{
	if (!obs_up)
		skip();
	inactive_applies(*state, false);
}

static void group_inactive_applies(void **state)
{
	if (!obs_up)
		skip();
	inactive_applies(*state, true);
}

/* The same in a scene that is active: the tick leaves the actions queued
 * for the audio thread, which does not render this scene, so they stay
 * queued until the scene is no longer active, and then the first tick
 * applies them all, in order. */
static void active_waits(struct fixture *fx, bool in_group)
{
	create_source(fx, AV_ID);
	choose_owner(fx, in_group);
	obs_sceneitem_t *item = obs_scene_add(fx->owner, fx->source);
	show_scene(fx);
	settle(item);
	check_item(fx, item, true, 0, 1, 0, "showing");

	activate_scene(fx);
	wait_frames(2);
	assert_true(obs_source_active(obs_scene_get_source(fx->owner)));
	check_item(fx, item, true, 0, 1, 0, "active");

	obs_sceneitem_set_visible(item, false);
	wait_frames(HOLD_FRAMES);
	check_item(fx, item, true, 1, 1, 0, "after hiding it in the active scene");

	obs_sceneitem_set_visible(item, true);
	obs_sceneitem_set_visible(item, false);
	wait_frames(HOLD_FRAMES);
	check_item(fx, item, true, 3, 1, 0, "after showing and hiding it again in the active scene");

	deactivate_scene(fx);
	settle(item);
	check_item(fx, item, false, 0, 1, 1, "after the scene stopped being active");
}

static void scene_active_waits(void **state)
{
	if (!obs_up)
		skip();
	active_waits(*state, false);
}

static void group_active_waits(void **state)
{
	if (!obs_up)
		skip();
	active_waits(*state, true);
}

/* A scene neither showing nor active still ticks: its queued hide
 * applies. */
static void hidden_scene_applies(void **state)
{
	struct fixture *fx = *state;
	if (!obs_up)
		skip();
	create_source(fx, AV_ID);
	choose_owner(fx, false);
	obs_sceneitem_t *item = obs_scene_add(fx->owner, fx->source);
	settle(item);
	check_item(fx, item, true, 0, 0, 0, "not showing");

	obs_sceneitem_set_visible(item, false);
	settle(item);
	check_item(fx, item, false, 0, 0, 0, "after hiding it");
}

/* ------------------------------------------------------------------------ */
/* Texrender reset                                                           */

struct tex_probe {
	obs_sceneitem_t *item;
	obs_sceneitem_t *plain;
	volatile long passes;
	volatile long fresh;
	volatile long stale;
	volatile long plain_render;
};

/* On the video thread, before the sources tick, in the graphics context:
 * plant a texrender on the first pass; on each later one, render it if it
 * was reset since the last pass (counted as fresh), else count it stale.
 * The plain item must never get one. */
static void tex_tick(void *param, float seconds)
{
	struct tex_probe *p = param;
	(void)seconds;

	obs_enter_graphics();
	if (p->plain->item_render)
		os_atomic_inc_long(&p->plain_render);
	if (!p->item->item_render) {
		p->item->item_render = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
		if (gs_texrender_begin(p->item->item_render, 4, 4))
			gs_texrender_end(p->item->item_render);
	} else if (gs_texrender_begin(p->item->item_render, 4, 4)) {
		gs_texrender_end(p->item->item_render);
		os_atomic_inc_long(&p->fresh);
	} else {
		os_atomic_inc_long(&p->stale);
	}
	obs_leave_graphics();
	os_atomic_inc_long(&p->passes);
}

static void texrender_resets(struct fixture *fx, bool in_group)
{
	create_source(fx, VIDEO_ID);
	choose_owner(fx, in_group);
	struct tex_probe probe = {0};
	probe.plain = obs_scene_add(fx->owner, fx->source);
	probe.item = obs_scene_add(fx->owner, fx->source);
	assert_null(probe.item->item_render);

	obs_add_tick_callback(tex_tick, &probe);
	for (int i = 0; i < MAX_FRAMES && os_atomic_load_long(&probe.passes) < PROBE_FRAMES + 1; i++)
		wait_frames(1);
	obs_remove_tick_callback(tex_tick, &probe);

	const long passes = os_atomic_load_long(&probe.passes);
	const long fresh = os_atomic_load_long(&probe.fresh);
	const long stale = os_atomic_load_long(&probe.stale);
	if (passes < PROBE_FRAMES + 1 || fresh != passes - 1 || stale != 0 || probe.plain_render != 0) {
		fprintf(stderr, "passes=%ld fresh=%ld stale=%ld plain=%ld\n", passes, fresh, stale, probe.plain_render);
		fail();
	}
	assert_non_null(probe.item->item_render);
	assert_null(probe.plain->item_render);
}

static void scene_texrender_resets(void **state)
{
	if (!obs_up)
		skip();
	texrender_resets(*state, false);
}

static void group_texrender_resets(void **state)
{
	if (!obs_up)
		skip();
	texrender_resets(*state, true);
}

/* ------------------------------------------------------------------------ */

static int tick_setup(void **state)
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

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: obs_reset_audio failed\n");
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	register_sources();
	obs_add_tick_callback(count_frame, NULL);
	return 0;
}

static int tick_teardown(void **state)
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
		cmocka_unit_test_setup_teardown(scene_inactive_applies, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(group_inactive_applies, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(scene_active_waits, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(group_active_waits, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(hidden_scene_applies, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(scene_texrender_resets, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(group_texrender_resets, fixture_setup, fixture_teardown),
	};
	return cmocka_run_group_tests(tests, tick_setup, tick_teardown);
}
