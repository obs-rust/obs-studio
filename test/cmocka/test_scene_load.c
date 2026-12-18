/* Characterizes scene_load() and scene_load_item(), the scene and group
 * source types' .load and the item reader under it
 * (libobs/obs-scene-load.c.h, #7148), on real scenes of a started libobs
 * with a 1920x1080 canvas. Each case creates a scene source with saved
 * settings and runs obs_source_load(), as a scene collection load does, and
 * reads the items back through the public getters and obs_sceneitem_save():
 *
 *   - every item reads "rot", "align" (top left when absent), "visible",
 *     "locked", "bounds_type", "bounds_align", "bounds_crop", the crop
 *     (a negative crop clamped to 0), "scale_filter", "blend_method",
 *     "blend_type", "id", "private_settings" (an empty object when absent)
 *     and the show and hide transitions;
 *   - with relative coordinates (the default) it reads "pos_rel",
 *     "scale_rel", "scale_ref" and "bounds_rel" when saved; a collection
 *     with only the pixel keys (an older version) converts "pos" and
 *     "bounds" from pixels of the scene's size and keeps "scale"; with
 *     "AbsoluteCoordinates" set it reads the pixel keys as stored;
 *   - the source is looked up by "source_uuid" when it is a full uuid, else
 *     (or when no source has it) by "name"; a missing source is skipped,
 *     and so is a group's backup entry ("group_item_backup");
 *   - each item added fires "item_add" on the scene; an item naming a group
 *     is a group item;
 *   - the scene first removes the items it has, takes "cx" and "cy" for a
 *     custom size, and "id_counter" only when saved.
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

#define BOX_ID "scene_load_box"
#define FADE_ID "scene_load_fade"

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

static const char *fade_name(void *type_data)
{
	(void)type_data;
	return "fade";
}

static void fade_video_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static bool fade_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output, uint32_t mixers,
			      size_t channels, size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio_output;
	(void)mixers;
	(void)channels;
	(void)sample_rate;
	return false;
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

static void assert_xy(const struct vec2 *v, float x, float y, const char *what)
{
	assert_near(v->x, x, what);
	assert_near(v->y, y, what);
}

static obs_source_t *create_box(const char *name)
{
	obs_source_t *box = obs_source_create(BOX_ID, name, NULL, NULL);
	assert_non_null(box);
	return box;
}

static int item_adds;

static void on_item_add(void *data, calldata_t *cd)
{
	(void)data;
	assert_non_null(calldata_ptr(cd, "scene"));
	assert_non_null(calldata_ptr(cd, "item"));
	item_adds++;
}

/* A scene source created with the settings of a saved collection, then
 * loaded; "item_add" is counted from before the load. */
static obs_scene_t *load_scene(const char *name, obs_data_t *settings)
{
	obs_source_t *source = obs_source_create("scene", name, settings, NULL);
	assert_non_null(source);
	item_adds = 0;
	signal_handler_connect(obs_source_get_signal_handler(source), "item_add", on_item_add, NULL);
	obs_source_load(source);
	signal_handler_disconnect(obs_source_get_signal_handler(source), "item_add", on_item_add, NULL);
	return obs_scene_from_source(source);
}

static void release_scene(obs_scene_t *scene)
{
	obs_source_t *source = obs_scene_get_source(scene);
	obs_source_remove(source);
	obs_scene_release(scene);
	drain();
}

struct items {
	obs_sceneitem_t *item[8];
	size_t num;
};

static bool collect(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct items *items = param;
	if (items->num < 8)
		items->item[items->num] = item;
	items->num++;
	return true;
}

static struct items items_of(obs_scene_t *scene)
{
	struct items items = {0};
	obs_scene_enum_items(scene, collect, &items);
	return items;
}

/* The item's fields as obs_sceneitem_save() writes them: the relative
 * values and "scale_ref" without a conversion. */
static obs_data_t *saved(obs_sceneitem_t *item)
{
	obs_data_array_t *array = obs_data_array_create();
	obs_sceneitem_save(item, array);
	assert_int_equal(obs_data_array_count(array), 1);
	obs_data_t *data = obs_data_array_item(array, 0);
	obs_data_array_release(array);
	return data;
}

static void assert_saved_vec2(obs_data_t *data, const char *key, float x, float y)
{
	struct vec2 v;
	obs_data_get_vec2(data, key, &v);
	assert_xy(&v, x, y, key);
}

/* One item with every field away from its default. */
static obs_data_t *full_item(const char *name, const char *uuid)
{
	obs_data_t *item = obs_data_create();
	obs_data_set_string(item, "name", name);
	obs_data_set_string(item, "source_uuid", uuid);
	obs_data_set_bool(item, "visible", false);
	obs_data_set_bool(item, "locked", true);
	obs_data_set_double(item, "rot", 45.0);
	obs_data_set_int(item, "align", OBS_ALIGN_BOTTOM | OBS_ALIGN_RIGHT);
	obs_data_set_int(item, "bounds_type", OBS_BOUNDS_SCALE_INNER);
	obs_data_set_int(item, "bounds_align", OBS_ALIGN_CENTER);
	obs_data_set_bool(item, "bounds_crop", true);
	obs_data_set_int(item, "crop_left", 1);
	obs_data_set_int(item, "crop_top", 2);
	obs_data_set_int(item, "crop_right", 3);
	obs_data_set_int(item, "crop_bottom", 4);
	obs_data_set_int(item, "id", 7);
	obs_data_set_string(item, "scale_filter", "lanczos");
	obs_data_set_string(item, "blend_method", "srgb_off");
	obs_data_set_string(item, "blend_type", "screen");

	struct vec2 v;
	vec2_set(&v, 960.0f, 0.0f);
	obs_data_set_vec2(item, "pos", &v);
	vec2_set(&v, 2.0f, 3.0f);
	obs_data_set_vec2(item, "scale", &v);
	vec2_set(&v, 540.0f, 270.0f);
	obs_data_set_vec2(item, "bounds", &v);
	vec2_set(&v, -0.5f, 0.5f);
	obs_data_set_vec2(item, "pos_rel", &v);
	vec2_set(&v, 0.25f, 0.75f);
	obs_data_set_vec2(item, "scale_rel", &v);
	vec2_set(&v, 1280.0f, 720.0f);
	obs_data_set_vec2(item, "scale_ref", &v);
	vec2_set(&v, 0.5f, 1.0f);
	obs_data_set_vec2(item, "bounds_rel", &v);

	obs_data_t *private_settings = obs_data_create();
	obs_data_set_string(private_settings, "note", "kept");
	obs_data_set_obj(item, "private_settings", private_settings);
	obs_data_release(private_settings);

	obs_data_t *show = obs_data_create();
	obs_data_set_string(show, "id", FADE_ID);
	obs_data_set_string(show, "name", "show fade");
	obs_data_set_int(show, "duration", 300);
	obs_data_set_obj(item, "show_transition", show);
	obs_data_release(show);

	obs_data_t *hide = obs_data_create();
	obs_data_set_int(hide, "duration", 200);
	obs_data_set_obj(item, "hide_transition", hide);
	obs_data_release(hide);
	return item;
}

static obs_data_t *scene_settings(obs_data_t *const *items, size_t count)
{
	obs_data_t *settings = obs_data_create();
	obs_data_array_t *array = obs_data_array_create();
	for (size_t i = 0; i < count; i++)
		obs_data_array_push_back(array, items[i]);
	obs_data_set_array(settings, "items", array);
	obs_data_array_release(array);
	return settings;
}

static void check_full_item(bool absolute)
{
	if (!obs_up)
		skip();
	set_absolute_coordinates(absolute);

	obs_source_t *box = create_box(named("full box"));
	obs_data_t *item_data = full_item(obs_source_get_name(box), obs_source_get_uuid(box));
	obs_data_t *settings = scene_settings(&item_data, 1);
	obs_data_release(item_data);
	obs_scene_t *scene = load_scene(named("full"), settings);
	obs_data_release(settings);

	struct items items = items_of(scene);
	assert_int_equal(items.num, 1);
	assert_int_equal(item_adds, 1);
	obs_sceneitem_t *item = items.item[0];

	assert_ptr_equal(obs_sceneitem_get_source(item), box);
	assert_false(obs_sceneitem_is_group(item));
	assert_false(obs_sceneitem_visible(item));
	assert_true(obs_sceneitem_locked(item));
	assert_near(obs_sceneitem_get_rot(item), 45.0, "rot");
	assert_int_equal(obs_sceneitem_get_alignment(item), OBS_ALIGN_BOTTOM | OBS_ALIGN_RIGHT);
	assert_int_equal(obs_sceneitem_get_bounds_type(item), OBS_BOUNDS_SCALE_INNER);
	assert_int_equal(obs_sceneitem_get_bounds_alignment(item), OBS_ALIGN_CENTER);
	assert_true(obs_sceneitem_get_bounds_crop(item));
	struct obs_sceneitem_crop crop;
	obs_sceneitem_get_crop(item, &crop);
	assert_int_equal(crop.left, 1);
	assert_int_equal(crop.top, 2);
	assert_int_equal(crop.right, 3);
	assert_int_equal(crop.bottom, 4);
	assert_int_equal(obs_sceneitem_get_id(item), 7);
	assert_int_equal(obs_sceneitem_get_scale_filter(item), OBS_SCALE_LANCZOS);
	assert_int_equal(obs_sceneitem_get_blending_method(item), OBS_BLEND_METHOD_SRGB_OFF);
	assert_int_equal(obs_sceneitem_get_blending_mode(item), OBS_BLEND_SCREEN);

	obs_data_t *private_settings = obs_sceneitem_get_private_settings(item);
	assert_string_equal(obs_data_get_string(private_settings, "note"), "kept");
	obs_data_release(private_settings);

	obs_source_t *show = obs_sceneitem_get_transition(item, true);
	assert_non_null(show);
	assert_string_equal(obs_source_get_id(show), FADE_ID);
	assert_string_equal(obs_source_get_name(show), "show fade");
	assert_int_equal(obs_sceneitem_get_transition_duration(item, true), 300);
	assert_null(obs_sceneitem_get_transition(item, false));
	assert_int_equal(obs_sceneitem_get_transition_duration(item, false), 200);

	obs_data_t *data = saved(item);
	if (absolute) {
		/* The pixel keys as stored; the relative ones are not read. */
		struct vec2 v;
		obs_sceneitem_get_pos(item, &v);
		assert_xy(&v, 960.0f, 0.0f, "pos");
		obs_sceneitem_get_scale(item, &v);
		assert_xy(&v, 2.0f, 3.0f, "scale");
		obs_sceneitem_get_bounds(item, &v);
		assert_xy(&v, 540.0f, 270.0f, "bounds");
		assert_false(obs_data_has_user_value(data, "pos_rel"));
		/* "scale_ref" is read only with relative coordinates. */
		assert_saved_vec2(data, "scale_ref", 1920.0f, 1080.0f);
	} else {
		assert_saved_vec2(data, "pos_rel", -0.5f, 0.5f);
		assert_saved_vec2(data, "scale_rel", 0.25f, 0.75f);
		assert_saved_vec2(data, "scale_ref", 1280.0f, 720.0f);
		assert_saved_vec2(data, "bounds_rel", 0.5f, 1.0f);
		/* The same values through the getters, in pixels of 1920x1080. */
		struct vec2 v;
		obs_sceneitem_get_pos(item, &v);
		assert_xy(&v, 690.0f, 810.0f, "pos");
		obs_sceneitem_get_scale(item, &v);
		assert_xy(&v, 0.25f * 1080.0f / 720.0f, 0.75f * 1080.0f / 720.0f, "scale");
		obs_sceneitem_get_bounds(item, &v);
		assert_xy(&v, 270.0f, 540.0f, "bounds");
	}
	obs_data_release(data);

	release_scene(scene);
	obs_source_release(box);
}

static void full_item_relative(void **state)
{
	(void)state;
	check_full_item(false);
}

static void full_item_absolute(void **state)
{
	(void)state;
	check_full_item(true);
}

/* A collection saved before relative coordinates: only "pos", "scale" and
 * "bounds", and no "align", "private_settings" or transitions. */
static void check_pixel_only(bool absolute)
{
	if (!obs_up)
		skip();
	set_absolute_coordinates(absolute);

	obs_source_t *box = create_box(named("old box"));
	obs_data_t *item_data = obs_data_create();
	obs_data_set_string(item_data, "name", obs_source_get_name(box));
	obs_data_set_bool(item_data, "visible", true);
	obs_data_set_int(item_data, "crop_left", -100);
	obs_data_set_int(item_data, "crop_bottom", 5);
	struct vec2 v;
	vec2_set(&v, 480.0f, 270.0f);
	obs_data_set_vec2(item_data, "pos", &v);
	vec2_set(&v, 2.0f, 0.5f);
	obs_data_set_vec2(item_data, "scale", &v);
	vec2_set(&v, 540.0f, 1080.0f);
	obs_data_set_vec2(item_data, "bounds", &v);
	obs_data_t *settings = scene_settings(&item_data, 1);
	obs_data_release(item_data);
	obs_scene_t *scene = load_scene(named("old"), settings);
	obs_data_release(settings);

	struct items items = items_of(scene);
	assert_int_equal(items.num, 1);
	obs_sceneitem_t *item = items.item[0];

	assert_true(obs_sceneitem_visible(item));
	assert_false(obs_sceneitem_locked(item));
	assert_int_equal(obs_sceneitem_get_alignment(item), OBS_ALIGN_TOP | OBS_ALIGN_LEFT);
	assert_int_equal(obs_sceneitem_get_bounds_type(item), OBS_BOUNDS_NONE);
	assert_int_equal(obs_sceneitem_get_scale_filter(item), OBS_SCALE_DISABLE);
	assert_int_equal(obs_sceneitem_get_blending_method(item), OBS_BLEND_METHOD_DEFAULT);
	assert_int_equal(obs_sceneitem_get_blending_mode(item), OBS_BLEND_NORMAL);
	assert_null(obs_sceneitem_get_transition(item, true));
	assert_int_equal(obs_sceneitem_get_transition_duration(item, true), 0);

	struct obs_sceneitem_crop crop;
	obs_sceneitem_get_crop(item, &crop);
	assert_int_equal(crop.left, 0);
	assert_int_equal(crop.bottom, 5);

	obs_data_t *private_settings = obs_sceneitem_get_private_settings(item);
	assert_non_null(private_settings);
	assert_null(obs_data_first(private_settings));
	obs_data_release(private_settings);

	obs_data_t *data = saved(item);
	if (absolute) {
		assert_false(obs_data_has_user_value(data, "pos_rel"));
		assert_saved_vec2(data, "pos", 480.0f, 270.0f);
		assert_saved_vec2(data, "scale", 2.0f, 0.5f);
		assert_saved_vec2(data, "bounds", 540.0f, 1080.0f);
	} else {
		/* "pos" and "bounds" convert from 1920x1080, "scale" is kept. */
		assert_saved_vec2(data, "pos_rel", (2.0f * 480.0f - 1920.0f) / 1080.0f, 2.0f * 270.0f / 1080.0f - 1.0f);
		assert_saved_vec2(data, "scale_rel", 2.0f, 0.5f);
		assert_saved_vec2(data, "bounds_rel", 1.0f, 2.0f);
		v.x = v.y = 0.0f;
		obs_sceneitem_get_pos(item, &v);
		assert_xy(&v, 480.0f, 270.0f, "pos");
	}
	obs_data_release(data);

	release_scene(scene);
	obs_source_release(box);
}

static void pixel_only_relative(void **state)
{
	(void)state;
	check_pixel_only(false);
}

static void pixel_only_absolute(void **state)
{
	(void)state;
	check_pixel_only(true);
}

static obs_data_t *named_item(const char *name, const char *uuid, int64_t id)
{
	obs_data_t *item = obs_data_create();
	obs_data_set_string(item, "name", name);
	if (uuid)
		obs_data_set_string(item, "source_uuid", uuid);
	if (id)
		obs_data_set_int(item, "id", id);
	return item;
}

/* The source lookups, a missing source, a group's backup entry and a
 * group item. */
static void lookups(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	set_absolute_coordinates(false);

	obs_source_t *by_uuid = create_box("lookup by uuid");
	obs_source_t *by_name = create_box("lookup by name");
	obs_source_t *unknown_uuid = create_box("lookup unknown uuid");
	obs_source_t *group = obs_source_create("group", "lookup group", NULL, NULL);
	assert_non_null(group);

	/* A uuid nobody has, at the full length. */
	const char *nobody = "00000000-0000-4000-8000-000000000000";
	assert_int_equal(strlen(nobody), strlen(obs_source_get_uuid(by_uuid)));

	obs_data_t *items[] = {
		/* Found by uuid although the name is someone else's. */
		named_item("lookup by name", obs_source_get_uuid(by_uuid), 1),
		/* A short uuid is not looked up: found by name. */
		named_item("lookup by name", "abc", 2),
		/* A full uuid nobody has: found by name. */
		named_item("lookup unknown uuid", nobody, 3),
		/* Missing: skipped. */
		named_item("lookup missing", NULL, 4),
		/* A backup entry: skipped although its source exists. */
		named_item("lookup by uuid", NULL, 5),
		named_item("lookup group", NULL, 6),
	};
	obs_data_set_bool(items[4], "group_item_backup", true);
	obs_data_t *settings = scene_settings(items, sizeof(items) / sizeof(items[0]));
	for (size_t i = 0; i < sizeof(items) / sizeof(items[0]); i++)
		obs_data_release(items[i]);
	obs_scene_t *scene = load_scene("lookups", settings);
	obs_data_release(settings);

	struct items got = items_of(scene);
	assert_int_equal(got.num, 4);
	assert_int_equal(item_adds, 4);
	assert_ptr_equal(obs_sceneitem_get_source(got.item[0]), by_uuid);
	assert_int_equal(obs_sceneitem_get_id(got.item[0]), 1);
	assert_ptr_equal(obs_sceneitem_get_source(got.item[1]), by_name);
	assert_int_equal(obs_sceneitem_get_id(got.item[1]), 2);
	assert_ptr_equal(obs_sceneitem_get_source(got.item[2]), unknown_uuid);
	assert_int_equal(obs_sceneitem_get_id(got.item[2]), 3);
	assert_ptr_equal(obs_sceneitem_get_source(got.item[3]), group);
	assert_int_equal(obs_sceneitem_get_id(got.item[3]), 6);
	assert_false(obs_sceneitem_is_group(got.item[0]));
	assert_true(obs_sceneitem_is_group(got.item[3]));

	release_scene(scene);
	obs_source_release(group);
	obs_source_release(unknown_uuid);
	obs_source_release(by_name);
	obs_source_release(by_uuid);
}

/* A custom size, which relative coordinates convert with, and
 * "id_counter". */
static void custom_size(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	set_absolute_coordinates(false);

	obs_source_t *box = create_box("custom box");
	obs_data_t *item_data = named_item("custom box", NULL, 0);
	struct vec2 v;
	vec2_set(&v, 0.0f, 0.0f);
	obs_data_set_vec2(item_data, "pos_rel", &v);
	vec2_set(&v, 1.0f, 1.0f);
	obs_data_set_vec2(item_data, "scale_rel", &v);
	vec2_set(&v, 640.0f, 480.0f);
	obs_data_set_vec2(item_data, "scale_ref", &v);
	obs_data_t *settings = scene_settings(&item_data, 1);
	obs_data_release(item_data);
	obs_data_set_bool(settings, "custom_size", true);
	obs_data_set_int(settings, "cx", 640);
	obs_data_set_int(settings, "cy", 480);
	obs_data_set_int(settings, "id_counter", 41);
	obs_scene_t *scene = load_scene("custom", settings);
	obs_data_release(settings);

	obs_source_t *source = obs_scene_get_source(scene);
	assert_int_equal(obs_source_get_width(source), 640);
	assert_int_equal(obs_source_get_height(source), 480);

	struct items got = items_of(scene);
	assert_int_equal(got.num, 1);
	/* No "id": the item takes the next one after the saved counter. */
	assert_int_equal(obs_sceneitem_get_id(got.item[0]), 42);
	obs_sceneitem_get_pos(got.item[0], &v);
	assert_xy(&v, 320.0f, 240.0f, "pos");

	obs_sceneitem_t *added = obs_scene_add(scene, box);
	assert_int_equal(obs_sceneitem_get_id(added), 43);

	release_scene(scene);
	obs_source_release(box);
}

/* A scene saved without a custom size keeps the canvas size; without
 * "id_counter" the counter starts from 0. */
static void default_size(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	set_absolute_coordinates(false);

	obs_source_t *box = create_box("default box");
	obs_data_t *item_data = named_item("default box", NULL, 0);
	obs_data_t *settings = scene_settings(&item_data, 1);
	obs_data_release(item_data);
	obs_data_set_int(settings, "cx", 640);
	obs_data_set_int(settings, "cy", 480);
	obs_scene_t *scene = load_scene("default", settings);
	obs_data_release(settings);

	obs_source_t *source = obs_scene_get_source(scene);
	assert_int_equal(obs_source_get_width(source), 1920);
	assert_int_equal(obs_source_get_height(source), 1080);

	struct items got = items_of(scene);
	assert_int_equal(got.num, 1);
	assert_int_equal(obs_sceneitem_get_id(got.item[0]), 1);

	/* Loaded again, the counter goes on from where it was. */
	obs_source_load(source);
	got = items_of(scene);
	assert_int_equal(got.num, 1);
	assert_int_equal(obs_sceneitem_get_id(got.item[0]), 2);

	release_scene(scene);
	obs_source_release(box);
}

/* A second load replaces the items the scene has. */
static void reload(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	set_absolute_coordinates(false);

	obs_source_t *a = create_box("reload a");
	obs_source_t *b = create_box("reload b");
	obs_data_t *items[] = {named_item("reload a", NULL, 1), named_item("reload b", NULL, 2)};
	obs_data_t *settings = scene_settings(items, 2);
	obs_scene_t *scene = load_scene("reload", settings);
	obs_data_release(settings);
	assert_int_equal(items_of(scene).num, 2);

	/* The scene's own settings, as a collection reload leaves them. */
	obs_source_t *source = obs_scene_get_source(scene);
	settings = obs_source_get_settings(source);
	obs_data_array_t *array = obs_data_array_create();
	obs_data_array_push_back(array, items[1]);
	obs_data_set_array(settings, "items", array);
	obs_data_array_release(array);
	obs_source_load(source);

	struct items got = items_of(scene);
	assert_int_equal(got.num, 1);
	assert_ptr_equal(obs_sceneitem_get_source(got.item[0]), b);

	/* No "items" at all: the scene is left empty. */
	obs_data_erase(settings, "items");
	obs_data_release(settings);
	obs_source_load(source);
	assert_int_equal(items_of(scene).num, 0);

	obs_data_release(items[0]);
	obs_data_release(items[1]);
	release_scene(scene);
	obs_source_release(b);
	obs_source_release(a);
}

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

	struct obs_source_info box = {
		.id = BOX_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = box_name,
		.create = box_create,
		.destroy = box_destroy,
		.get_width = box_width,
		.get_height = box_height,
	};
	obs_register_source(&box);

	struct obs_source_info fade = {
		.id = FADE_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = fade_name,
		.create = box_create,
		.destroy = box_destroy,
		.video_render = fade_video_render,
		.audio_render = fade_audio_render,
	};
	obs_register_source(&fade);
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
		cmocka_unit_test(full_item_relative),
		cmocka_unit_test(full_item_absolute),
		cmocka_unit_test(pixel_only_relative),
		cmocka_unit_test(pixel_only_absolute),
		cmocka_unit_test(lookups),
		cmocka_unit_test(custom_size),
		cmocka_unit_test(default_size),
		cmocka_unit_test(reload),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
