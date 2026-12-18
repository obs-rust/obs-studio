/* Characterizes scene_save() and scene_save_item(), the scene and group
 * source types' .save and the item writer under it
 * (libobs/obs-scene-save.c.h, #7117), on real scenes of a started libobs
 * with a 1920x1080 canvas. Reached through obs_source_save() and
 * obs_source_get_settings(), as a scene collection save does, and through
 * obs_sceneitem_save():
 *
 *   - every item writes "name", "source_uuid", "visible", "locked", "rot",
 *     "scale_ref", "align", "bounds_type", "bounds_align", "bounds_crop",
 *     "crop_left/top/right/bottom", "id", "group_item_backup", "pos",
 *     "scale", "bounds", "scale_filter", "blend_method", "blend_type",
 *     "show_transition", "hide_transition" and "private_settings";
 *   - with relative coordinates (the default) it also writes "pos_rel",
 *     "scale_rel" and "bounds_rel", the stored values, and "pos", "scale"
 *     and "bounds" converted to pixels of the scene's size; with
 *     "AbsoluteCoordinates" set only the pixel values, as stored;
 *   - a group first writes each of its children, in the group's order, as a
 *     backup entry ("group_item_backup" true) with the child's transform
 *     taken out of the group (where it is drawn on the canvas), then the
 *     group itself; the group's own scene saves its children as plain items
 *     at their positions inside the group;
 *   - the scene writes "items" in its order, "id_counter", "custom_size", and
 *     "cx" and "cy" only for a scene with a custom size (a group's scene
 *     always has one), whose size is also what relative coordinates convert
 *     with.
 *
 * Public API only. obs_startup() and obs_reset_video() need a display and
 * OpenGL on Linux (run under xvfb-run); the cases skip without them. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <math.h>
#include <stdio.h>
#include <string.h>

#include <obs.h>

#define BOX_ID "scene_save_box"

static bool obs_up;

static const char *box_name(void *type_data)
{
	(void)type_data;
	return "box";
}

static void *box_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void box_destroy(void *data)
{
	(void)data;
}

static uint32_t box_width(void *data)
{
	(void)data;
	return 100;
}

static uint32_t box_height(void *data)
{
	(void)data;
	return 50;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

/* Each case names its sources after its coordinates: a released scene's
 * sources live on until shutdown, and a second source of the same name
 * would be renamed. */
static const char *mode_suffix = " rel";

static const char *named(const char *base)
{
	static char names[8][64];
	static unsigned next;
	char *name = names[next++ % 8];
	snprintf(name, sizeof(names[0]), "%s%s", base, mode_suffix);
	return name;
}

static void set_absolute_coordinates(bool absolute)
{
	mode_suffix = absolute ? " abs" : " rel";
	obs_data_t *private_data = obs_get_private_data();
	obs_data_set_bool(private_data, "AbsoluteCoordinates", absolute);
	obs_data_release(private_data);
}

static void assert_near(double actual, double expected, const char *what)
{
	if (fabs(actual - expected) > 0.01) {
		fprintf(stderr, "%s: expected %f, got %f\n", what, expected, actual);
		fail();
	}
}

static void assert_vec2(obs_data_t *data, const char *key, float x, float y)
{
	struct vec2 v;
	if (!obs_data_has_user_value(data, key)) {
		fprintf(stderr, "%s: not saved\n", key);
		fail();
	}
	obs_data_get_vec2(data, key, &v);
	assert_near(v.x, x, key);
	assert_near(v.y, y, key);
}

/* Pixels to relative coordinates on a scene of cx x cy, as
 * obs_scene_pos_from_absolute() does. */
static void assert_pos_rel(obs_data_t *data, float x, float y, float cx, float cy)
{
	assert_vec2(data, "pos_rel", (2.0f * x - cx) / cy, 2.0f * y / cy - 1.0f);
}

static obs_sceneitem_t *add_box(obs_scene_t *scene, const char *name, float x, float y)
{
	obs_source_t *box = obs_source_create(BOX_ID, name, NULL, NULL);
	assert_non_null(box);
	obs_sceneitem_t *item = obs_scene_add(scene, box);
	assert_non_null(item);
	obs_source_release(box);
	struct vec2 pos = {.x = x, .y = y};
	obs_sceneitem_set_pos(item, &pos);
	return item;
}

/* obs_source_save() of the scene, then its settings' "items". */
static obs_data_t *save_scene(obs_scene_t *scene, obs_data_array_t **items)
{
	obs_source_t *source = obs_scene_get_source(scene);
	obs_source_save(source);
	obs_data_t *settings = obs_source_get_settings(source);
	assert_non_null(settings);
	*items = obs_data_get_array(settings, "items");
	assert_non_null(*items);
	return settings;
}

static void assert_entry_name(obs_data_array_t *items, size_t idx, const char *name, bool backup)
{
	obs_data_t *entry = obs_data_array_item(items, idx);
	assert_non_null(entry);
	assert_string_equal(obs_data_get_string(entry, "name"), name);
	assert_int_equal(obs_data_get_bool(entry, "group_item_backup"), backup);
	assert_true(obs_data_has_user_value(entry, "group_item_backup"));
	obs_data_release(entry);
}

static void assert_relative_keys(obs_data_t *entry, bool absolute)
{
	assert_int_equal(obs_data_has_user_value(entry, "pos_rel"), !absolute);
	assert_int_equal(obs_data_has_user_value(entry, "scale_rel"), !absolute);
	assert_int_equal(obs_data_has_user_value(entry, "bounds_rel"), !absolute);
}

/* One item with every field away from its default, in a scene of the
 * canvas's size. */
static void check_plain_item(bool absolute)
{
	set_absolute_coordinates(absolute);
	obs_scene_t *scene = obs_scene_create(absolute ? "save plain abs" : "save plain rel");
	assert_non_null(scene);
	obs_sceneitem_t *item = add_box(scene, named("save plain box"), 480.0f, 270.0f);
	obs_source_t *box = obs_sceneitem_get_source(item);

	struct vec2 scale = {.x = 2.0f, .y = 0.5f};
	struct vec2 bounds = {.x = 200.0f, .y = 100.0f};
	struct obs_sceneitem_crop crop = {.left = 1, .top = 2, .right = 3, .bottom = 4};
	obs_sceneitem_set_scale(item, &scale);
	obs_sceneitem_set_rot(item, 45.0f);
	obs_sceneitem_set_alignment(item, OBS_ALIGN_CENTER);
	obs_sceneitem_set_bounds_type(item, OBS_BOUNDS_SCALE_INNER);
	obs_sceneitem_set_bounds_alignment(item, OBS_ALIGN_RIGHT);
	obs_sceneitem_set_bounds(item, &bounds);
	obs_sceneitem_set_bounds_crop(item, true);
	obs_sceneitem_set_crop(item, &crop);
	obs_sceneitem_set_scale_filter(item, OBS_SCALE_LANCZOS);
	obs_sceneitem_set_blending_method(item, OBS_BLEND_METHOD_SRGB_OFF);
	obs_sceneitem_set_blending_mode(item, OBS_BLEND_ADDITIVE);
	obs_sceneitem_set_transition_duration(item, true, 300);
	obs_sceneitem_set_visible(item, false);
	obs_sceneitem_set_locked(item, true);
	obs_data_t *priv = obs_sceneitem_get_private_settings(item);
	obs_data_set_int(priv, "mark", 7);
	obs_data_release(priv);

	obs_data_array_t *items;
	obs_data_t *settings = save_scene(scene, &items);
	assert_int_equal(obs_data_array_count(items), 1);

	obs_data_t *entry = obs_data_array_item(items, 0);
	assert_string_equal(obs_data_get_string(entry, "name"), named("save plain box"));
	assert_string_equal(obs_data_get_string(entry, "source_uuid"), obs_source_get_uuid(box));
	assert_true(obs_data_has_user_value(entry, "visible"));
	assert_false(obs_data_get_bool(entry, "visible"));
	assert_true(obs_data_get_bool(entry, "locked"));
	assert_near(obs_data_get_double(entry, "rot"), 45.0, "rot");
	assert_vec2(entry, "scale_ref", 1920.0f, 1080.0f);
	assert_int_equal(obs_data_get_int(entry, "align"), OBS_ALIGN_CENTER);
	assert_true(obs_data_has_user_value(entry, "align"));
	assert_int_equal(obs_data_get_int(entry, "bounds_type"), OBS_BOUNDS_SCALE_INNER);
	assert_int_equal(obs_data_get_int(entry, "bounds_align"), OBS_ALIGN_RIGHT);
	assert_true(obs_data_get_bool(entry, "bounds_crop"));
	assert_int_equal(obs_data_get_int(entry, "crop_left"), 1);
	assert_int_equal(obs_data_get_int(entry, "crop_top"), 2);
	assert_int_equal(obs_data_get_int(entry, "crop_right"), 3);
	assert_int_equal(obs_data_get_int(entry, "crop_bottom"), 4);
	assert_int_equal(obs_data_get_int(entry, "id"), obs_sceneitem_get_id(item));
	assert_false(obs_data_get_bool(entry, "group_item_backup"));
	assert_true(obs_data_has_user_value(entry, "group_item_backup"));

	assert_vec2(entry, "pos", 480.0f, 270.0f);
	assert_vec2(entry, "scale", 2.0f, 0.5f);
	assert_vec2(entry, "bounds", 200.0f, 100.0f);
	assert_relative_keys(entry, absolute);
	if (!absolute) {
		assert_pos_rel(entry, 480.0f, 270.0f, 1920.0f, 1080.0f);
		assert_vec2(entry, "scale_rel", 2.0f, 0.5f);
		assert_vec2(entry, "bounds_rel", 400.0f / 1080.0f, 200.0f / 1080.0f);
	}

	assert_string_equal(obs_data_get_string(entry, "scale_filter"), "lanczos");
	assert_string_equal(obs_data_get_string(entry, "blend_method"), "srgb_off");
	assert_string_equal(obs_data_get_string(entry, "blend_type"), "additive");

	obs_data_t *show = obs_data_get_obj(entry, "show_transition");
	assert_non_null(show);
	assert_int_equal(obs_data_get_int(show, "duration"), 300);
	assert_false(obs_data_has_user_value(show, "id"));
	obs_data_release(show);
	obs_data_t *hide = obs_data_get_obj(entry, "hide_transition");
	assert_non_null(hide);
	assert_int_equal(obs_data_get_int(hide, "duration"), obs_sceneitem_get_transition_duration(item, false));
	assert_false(obs_data_has_user_value(hide, "id"));
	obs_data_release(hide);

	obs_data_t *saved_priv = obs_data_get_obj(entry, "private_settings");
	assert_non_null(saved_priv);
	assert_int_equal(obs_data_get_int(saved_priv, "mark"), 7);
	obs_data_release(saved_priv);
	obs_data_release(entry);

	/* The scene: its last id, and no custom size. */
	assert_true(obs_data_has_user_value(settings, "id_counter"));
	assert_int_equal(obs_data_get_int(settings, "id_counter"), obs_sceneitem_get_id(item));
	assert_true(obs_data_has_user_value(settings, "custom_size"));
	assert_false(obs_data_get_bool(settings, "custom_size"));
	assert_false(obs_data_has_user_value(settings, "cx"));
	assert_false(obs_data_has_user_value(settings, "cy"));

	/* obs_sceneitem_save() writes the same entry after what is there. */
	obs_data_array_t *arr = obs_data_array_create();
	obs_data_t *first = obs_data_create();
	obs_data_array_push_back(arr, first);
	obs_data_release(first);
	obs_sceneitem_save(item, arr);
	assert_int_equal(obs_data_array_count(arr), 2);
	obs_data_t *again = obs_data_array_item(arr, 1);
	assert_string_equal(obs_data_get_string(again, "name"), named("save plain box"));
	assert_vec2(again, "pos", 480.0f, 270.0f);
	assert_relative_keys(again, absolute);
	obs_data_release(again);
	obs_data_array_release(arr);

	obs_data_array_release(items);
	obs_data_release(settings);
	obs_scene_release(scene);
	drain();
	set_absolute_coordinates(false);
}

/* A scene with a plain item and a group of two children, the group moved
 * after it was made so its children are drawn away from where they were. */
static void check_group(bool absolute)
{
	set_absolute_coordinates(absolute);
	obs_scene_t *scene = obs_scene_create(absolute ? "save group abs" : "save group rel");
	assert_non_null(scene);
	add_box(scene, named("save outside"), 10.0f, 20.0f);
	obs_sceneitem_t *children[2] = {
		add_box(scene, named("save child a"), 100.0f, 200.0f),
		add_box(scene, named("save child b"), 300.0f, 250.0f),
	};
	obs_sceneitem_t *group = obs_scene_insert_group(scene, named("save grp"), children, 2);
	assert_non_null(group);

	struct vec2 gpos;
	obs_sceneitem_get_pos(group, &gpos);
	struct vec2 moved = {.x = gpos.x + 50.0f, .y = gpos.y + 40.0f};
	obs_sceneitem_set_pos(group, &moved);

	struct vec2 inner[2];
	obs_sceneitem_get_pos(children[0], &inner[0]);
	obs_sceneitem_get_pos(children[1], &inner[1]);

	obs_data_array_t *items;
	obs_data_t *settings = save_scene(scene, &items);
	assert_int_equal(obs_data_array_count(items), 4);
	assert_entry_name(items, 0, named("save outside"), false);
	assert_entry_name(items, 1, named("save child a"), true);
	assert_entry_name(items, 2, named("save child b"), true);
	assert_entry_name(items, 3, named("save grp"), false);

	/* The backups carry the transform out of the group: where the
	 * children are drawn now. */
	const float expected[2][2] = {{150.0f, 240.0f}, {350.0f, 290.0f}};
	for (size_t i = 0; i < 2; i++) {
		obs_data_t *entry = obs_data_array_item(items, i + 1);
		assert_vec2(entry, "pos", expected[i][0], expected[i][1]);
		assert_vec2(entry, "scale", 1.0f, 1.0f);
		assert_near(obs_data_get_double(entry, "rot"), 0.0, "backup rot");
		assert_int_equal(obs_data_get_int(entry, "id"), obs_sceneitem_get_id(children[i]));
		assert_relative_keys(entry, absolute);
		if (!absolute)
			assert_pos_rel(entry, expected[i][0], expected[i][1], 1920.0f, 1080.0f);
		obs_data_release(entry);
	}

	obs_data_t *group_entry = obs_data_array_item(items, 3);
	assert_vec2(group_entry, "pos", moved.x, moved.y);
	assert_int_equal(obs_data_get_int(group_entry, "id"), obs_sceneitem_get_id(group));
	assert_relative_keys(group_entry, absolute);
	obs_data_release(group_entry);

	obs_data_t *outside_entry = obs_data_array_item(items, 0);
	assert_vec2(outside_entry, "pos", 10.0f, 20.0f);
	obs_data_release(outside_entry);

	assert_int_equal(obs_data_get_int(settings, "id_counter"), obs_sceneitem_get_id(group));
	assert_false(obs_data_get_bool(settings, "custom_size"));
	obs_data_array_release(items);
	obs_data_release(settings);

	/* obs_sceneitem_save() of the group: its children first, then it. */
	obs_data_array_t *arr = obs_data_array_create();
	obs_sceneitem_save(group, arr);
	assert_int_equal(obs_data_array_count(arr), 3);
	assert_entry_name(arr, 0, named("save child a"), true);
	assert_entry_name(arr, 1, named("save child b"), true);
	assert_entry_name(arr, 2, named("save grp"), false);
	for (size_t i = 0; i < 2; i++) {
		obs_data_t *entry = obs_data_array_item(arr, i);
		assert_vec2(entry, "pos", expected[i][0], expected[i][1]);
		obs_data_release(entry);
	}
	obs_data_array_release(arr);

	/* A child on its own is no backup, at its position in the group. */
	arr = obs_data_array_create();
	obs_sceneitem_save(children[0], arr);
	assert_int_equal(obs_data_array_count(arr), 1);
	assert_entry_name(arr, 0, named("save child a"), false);
	obs_data_t *alone = obs_data_array_item(arr, 0);
	assert_vec2(alone, "pos", inner[0].x, inner[0].y);
	obs_data_release(alone);
	obs_data_array_release(arr);

	/* The group's own scene: plain children, and always a custom size. */
	obs_scene_t *group_scene = obs_sceneitem_group_get_scene(group);
	obs_source_t *group_source = obs_sceneitem_get_source(group);
	settings = save_scene(group_scene, &items);
	assert_int_equal(obs_data_array_count(items), 2);
	assert_entry_name(items, 0, named("save child a"), false);
	assert_entry_name(items, 1, named("save child b"), false);
	for (size_t i = 0; i < 2; i++) {
		obs_data_t *entry = obs_data_array_item(items, i);
		assert_vec2(entry, "pos", inner[i].x, inner[i].y);
		obs_data_release(entry);
	}
	assert_true(obs_data_get_bool(settings, "custom_size"));
	assert_int_equal(obs_data_get_int(settings, "cx"), obs_source_get_width(group_source));
	assert_int_equal(obs_data_get_int(settings, "cy"), obs_source_get_height(group_source));
	assert_true(obs_data_get_int(settings, "cx") > 0);
	obs_data_array_release(items);
	obs_data_release(settings);

	obs_scene_release(scene);
	drain();
	set_absolute_coordinates(false);
}

/* A scene whose size was loaded as a custom one: saved with it, and its
 * items' relative coordinates convert with it, not the canvas. */
static void check_custom_size(bool absolute)
{
	set_absolute_coordinates(absolute);
	obs_data_t *load = obs_data_create();
	obs_data_set_bool(load, "custom_size", true);
	obs_data_set_int(load, "cx", 500);
	obs_data_set_int(load, "cy", 400);
	obs_source_t *source = obs_source_create("scene", absolute ? "save custom abs" : "save custom rel", load, NULL);
	obs_data_release(load);
	assert_non_null(source);
	obs_source_load(source);
	obs_scene_t *scene = obs_scene_from_source(source);
	assert_non_null(scene);
	assert_int_equal(obs_source_get_width(source), 500);

	obs_sceneitem_t *item = add_box(scene, named("save custom box"), 100.0f, 100.0f);

	obs_data_array_t *items;
	obs_data_t *settings = save_scene(scene, &items);
	assert_true(obs_data_get_bool(settings, "custom_size"));
	assert_int_equal(obs_data_get_int(settings, "cx"), 500);
	assert_int_equal(obs_data_get_int(settings, "cy"), 400);
	assert_int_equal(obs_data_get_int(settings, "id_counter"), obs_sceneitem_get_id(item));
	assert_int_equal(obs_data_array_count(items), 1);

	obs_data_t *entry = obs_data_array_item(items, 0);
	assert_vec2(entry, "scale_ref", 500.0f, 400.0f);
	assert_vec2(entry, "pos", 100.0f, 100.0f);
	assert_vec2(entry, "scale", 1.0f, 1.0f);
	assert_relative_keys(entry, absolute);
	if (!absolute) {
		assert_pos_rel(entry, 100.0f, 100.0f, 500.0f, 400.0f);
		assert_vec2(entry, "scale_rel", 1.0f, 1.0f);
	}
	obs_data_release(entry);

	obs_data_array_release(items);
	obs_data_release(settings);
	obs_source_release(source);
	drain();
	set_absolute_coordinates(false);
}

/* An empty scene: no items, an id counter of 0. */
static void check_empty(bool absolute)
{
	set_absolute_coordinates(absolute);
	obs_scene_t *scene = obs_scene_create(absolute ? "save empty abs" : "save empty rel");
	assert_non_null(scene);
	obs_data_array_t *items;
	obs_data_t *settings = save_scene(scene, &items);
	assert_int_equal(obs_data_array_count(items), 0);
	assert_true(obs_data_has_user_value(settings, "id_counter"));
	assert_int_equal(obs_data_get_int(settings, "id_counter"), 0);
	assert_false(obs_data_get_bool(settings, "custom_size"));
	obs_data_array_release(items);
	obs_data_release(settings);
	obs_scene_release(scene);
	drain();
	set_absolute_coordinates(false);
}

#define BOTH_COORDINATES(name)                    \
	static void name##_relative(void **state) \
	{                                         \
		(void)state;                      \
		if (!obs_up)                      \
			skip();                   \
		check_##name(false);              \
	}                                         \
	static void name##_absolute(void **state) \
	{                                         \
		(void)state;                      \
		if (!obs_up)                      \
			skip();                   \
		check_##name(true);               \
	}

BOTH_COORDINATES(plain_item)
BOTH_COORDINATES(group)
BOTH_COORDINATES(custom_size)
BOTH_COORDINATES(empty)

static int setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 60,
		.fps_den = 1,
		.base_width = 1920,
		.base_height = 1080,
		.output_width = 1920,
		.output_height = 1080,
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

	struct obs_source_info info = {
		.id = BOX_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = box_name,
		.create = box_create,
		.destroy = box_destroy,
		.get_width = box_width,
		.get_height = box_height,
	};
	obs_register_source(&info);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up) {
		drain();
		obs_shutdown();
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(plain_item_relative),  cmocka_unit_test(plain_item_absolute),
		cmocka_unit_test(group_relative),       cmocka_unit_test(group_absolute),
		cmocka_unit_test(custom_size_relative), cmocka_unit_test(custom_size_absolute),
		cmocka_unit_test(empty_relative),       cmocka_unit_test(empty_absolute),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
