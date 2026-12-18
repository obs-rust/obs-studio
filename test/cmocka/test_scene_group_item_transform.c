/* Characterizes get_ungrouped_transform(), remove_group_transform() and
 * apply_group_transform() (libobs/obs-scenes-group-item-transform.c.h,
 * #7234), which carry an item's position, scale and rotation between a
 * group's space and the scene holding the group, on real scenes of a started
 * libobs with a 1920x1080 canvas, through the public calls that run them:
 *
 *   - obs_scene_insert_group() applies the group's inverse transform to each
 *     item it takes in: every item stays where it was drawn, with its scale
 *     and rotation unchanged (the new group has no rotation or scale);
 *   - obs_sceneitem_group_remove_item() takes the group's transform out of
 *     the item: it is drawn where it was, its rotation gains the group's
 *     rotation and its scale is multiplied by the group's scale;
 *   - obs_sceneitem_group_ungroup() gives each new scene item the same
 *     values as a removal does;
 *   - a scene save writes each grouped child's backup entry
 *     ("group_item_backup") with those same values (with relative
 *     coordinates its pixel "scale" is the item's own, as
 *     test_scene_save pins);
 *   - obs_sceneitem_group_add_item() takes the group's transform out of the
 *     item and puts its inverse back in, so the item keeps its position,
 *     scale and rotation but now counts from the group: it is drawn where the
 *     group's transform puts its old place (kept as in C, not endorsed;
 *     test_sceneitem_group_add_remove pins the same);
 *   - all of it with relative coordinates (the default) and with
 *     "AbsoluteCoordinates" set, where no conversion runs.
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
#include <graphics/matrix4.h>

#define BOX_ID "scene_group_item_transform_box"
#define GROUP_ROT 90.0f
#define GROUP_SCALE 2.0f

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

/* Each case names its sources after its coordinates and its own tag: a
 * released scene's sources live on until shutdown, and a second source of
 * the same name would be renamed. */
static const char *mode_suffix = " rel";

static const char *named(const char *tag, const char *base)
{
	static char names[8][64];
	static unsigned next;
	char *name = names[next++ % 8];
	snprintf(name, sizeof(names[0]), "%s %s%s", tag, base, mode_suffix);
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

static void assert_vec2_near(const struct vec2 *actual, const struct vec2 *expected, const char *what)
{
	assert_near(actual->x, expected->x, what);
	assert_near(actual->y, expected->y, what);
}

static void assert_matrix_near(const struct matrix4 *actual, const struct matrix4 *expected, const char *what)
{
	const float *a = actual->x.ptr;
	const float *e = expected->x.ptr;
	for (int i = 0; i < 16; i++) {
		if (fabs(a[i] - e[i]) > 0.01) {
			fprintf(stderr, "%s: lane %d expected %f, got %f\n", what, i, e[i], a[i]);
			fail();
		}
	}
}

/* The values an item reports, in pixels. */
struct xform {
	struct vec2 pos;
	struct vec2 scale;
	float rot;
};

static struct xform xform_of(obs_sceneitem_t *item)
{
	struct xform x;
	obs_sceneitem_get_pos(item, &x.pos);
	obs_sceneitem_get_scale(item, &x.scale);
	x.rot = obs_sceneitem_get_rot(item);
	return x;
}

static void assert_xform_near(const struct xform *actual, const struct xform *expected, const char *what)
{
	assert_vec2_near(&actual->pos, &expected->pos, what);
	assert_vec2_near(&actual->scale, &expected->scale, what);
	assert_near(actual->rot, expected->rot, what);
}

/* Where an item's box lands on the canvas: its box transform, through the
 * group's draw transform when it is in `group`. */
static struct matrix4 on_canvas(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	struct matrix4 box;
	obs_sceneitem_get_box_transform(item, &box);
	if (!group)
		return box;

	struct matrix4 draw, out;
	obs_sceneitem_get_draw_transform(group, &draw);
	matrix4_mul(&out, &box, &draw);
	return out;
}

static obs_sceneitem_t *add_box(obs_scene_t *scene, const char *name, float x, float y, float sx, float sy, float rot)
{
	obs_source_t *box = obs_source_create(BOX_ID, name, NULL, NULL);
	assert_non_null(box);
	obs_sceneitem_t *item = obs_scene_add(scene, box);
	assert_non_null(item);
	obs_source_release(box);

	struct vec2 pos = {x, y};
	struct vec2 scale = {sx, sy};
	obs_sceneitem_set_pos(item, &pos);
	obs_sceneitem_set_scale(item, &scale);
	obs_sceneitem_set_rot(item, rot);
	obs_sceneitem_force_update_transform(item);
	return item;
}

/* A scene with boxes a and b grouped, then the group moved, turned a
 * quarter and doubled. */
struct fixture {
	obs_scene_t *scene;
	obs_sceneitem_t *a, *b, *group;
	struct xform a_before;
	struct matrix4 a_drawn_before;
};

static void make_fixture(struct fixture *f, const char *tag)
{
	memset(f, 0, sizeof(*f));
	f->scene = obs_scene_create(named(tag, "scene"));
	assert_non_null(f->scene);
	f->a = add_box(f->scene, named(tag, "a"), 300.0f, 200.0f, 1.5f, 0.75f, 20.0f);
	f->b = add_box(f->scene, named(tag, "b"), 700.0f, 400.0f, 1.0f, 1.0f, 0.0f);
	f->a_before = xform_of(f->a);
	f->a_drawn_before = on_canvas(NULL, f->a);

	obs_sceneitem_t *items[] = {f->a, f->b};
	f->group = obs_scene_insert_group(f->scene, named(tag, "group"), items, 2);
	assert_non_null(f->group);
}

static void transform_group(struct fixture *f)
{
	struct vec2 pos;
	obs_sceneitem_get_pos(f->group, &pos);
	pos.x += 150.0f;
	pos.y -= 40.0f;
	struct vec2 scale = {GROUP_SCALE, GROUP_SCALE};
	obs_sceneitem_set_pos(f->group, &pos);
	obs_sceneitem_set_scale(f->group, &scale);
	obs_sceneitem_set_rot(f->group, GROUP_ROT);
	obs_sceneitem_force_update_transform(f->group);
}

static void free_fixture(struct fixture *f)
{
	obs_scene_release(f->scene);
	drain();
}

/* What a removal of a from the transformed group gives: the values and where
 * it is drawn. */
static struct xform expected_ungrouped(struct fixture *f, struct matrix4 *drawn)
{
	struct xform in_group = xform_of(f->a);
	*drawn = on_canvas(f->group, f->a);
	struct xform out = in_group;
	out.rot = in_group.rot + GROUP_ROT;
	out.scale.x = in_group.scale.x * GROUP_SCALE;
	out.scale.y = in_group.scale.y * GROUP_SCALE;
	return out;
}

/* obs_scene_insert_group(): the items stay where they were drawn, values
 * unchanged. */
static void check_insert(bool absolute)
{
	set_absolute_coordinates(absolute);
	struct fixture f;
	make_fixture(&f, "insert");

	struct xform a_in_group = xform_of(f.a);
	assert_vec2_near(&a_in_group.scale, &f.a_before.scale, "insert scale");
	assert_near(a_in_group.rot, f.a_before.rot, "insert rot");
	struct matrix4 drawn = on_canvas(f.group, f.a);
	assert_matrix_near(&drawn, &f.a_drawn_before, "insert drawn");

	free_fixture(&f);
}

/* obs_sceneitem_group_remove_item(): drawn where it was, rotation and scale
 * folded out of the group. */
static void check_remove(bool absolute)
{
	set_absolute_coordinates(absolute);
	struct fixture f;
	make_fixture(&f, "remove");
	transform_group(&f);

	struct matrix4 drawn;
	struct xform expected = expected_ungrouped(&f, &drawn);
	obs_sceneitem_group_remove_item(f.group, f.a);

	struct xform after = xform_of(f.a);
	assert_vec2_near(&after.scale, &expected.scale, "remove scale");
	assert_near(after.rot, expected.rot, "remove rot");
	struct matrix4 now = on_canvas(NULL, f.a);
	assert_matrix_near(&now, &drawn, "remove drawn");

	free_fixture(&f);
}

static bool find_a(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct fixture *f = param;
	if (obs_sceneitem_get_source(item) == obs_sceneitem_get_source(f->a) && item != f->a) {
		f->a = item;
		return false;
	}
	return true;
}

/* obs_sceneitem_group_ungroup(): the new item carries the removal's
 * values. */
static void check_ungroup(bool absolute)
{
	set_absolute_coordinates(absolute);
	struct fixture f;
	make_fixture(&f, "ungroup");
	transform_group(&f);

	struct matrix4 drawn;
	struct xform expected = expected_ungrouped(&f, &drawn);
	obs_sceneitem_t *old_a = f.a;
	obs_sceneitem_addref(old_a);
	obs_sceneitem_group_ungroup(f.group);
	obs_scene_enum_items(f.scene, find_a, &f);
	assert_ptr_not_equal(f.a, old_a);
	obs_sceneitem_release(old_a);

	struct xform after = xform_of(f.a);
	assert_vec2_near(&after.scale, &expected.scale, "ungroup scale");
	assert_near(after.rot, expected.rot, "ungroup rot");
	struct matrix4 now = on_canvas(NULL, f.a);
	assert_matrix_near(&now, &drawn, "ungroup drawn");

	free_fixture(&f);
}

/* The scene save's backup entry for a carries the removal's values, the
 * position in pixels. */
static void check_save(bool absolute)
{
	set_absolute_coordinates(absolute);
	struct fixture f;
	make_fixture(&f, "save");
	transform_group(&f);
	struct xform in_group = xform_of(f.a);
	struct matrix4 drawn;
	struct xform expected = expected_ungrouped(&f, &drawn);
	(void)drawn;
	/* With relative coordinates the save writes "scale" in pixels from the
	 * item's own scale, not the ungrouped one (test_scene_save pins it). */
	if (!absolute)
		expected.scale = in_group.scale;

	/* What a removal gives for the position, on a twin fixture. */
	struct fixture twin;
	make_fixture(&twin, "save twin");
	transform_group(&twin);
	obs_sceneitem_group_remove_item(twin.group, twin.a);
	expected.pos = xform_of(twin.a).pos;
	free_fixture(&twin);

	obs_source_save(obs_scene_get_source(f.scene));
	obs_data_t *settings = obs_source_get_settings(obs_scene_get_source(f.scene));
	obs_data_array_t *items = obs_data_get_array(settings, "items");
	assert_non_null(items);

	bool found = false;
	for (size_t i = 0; i < obs_data_array_count(items); i++) {
		obs_data_t *entry = obs_data_array_item(items, i);
		if (obs_data_get_bool(entry, "group_item_backup") &&
		    strcmp(obs_data_get_string(entry, "name"), obs_source_get_name(obs_sceneitem_get_source(f.a))) ==
			    0) {
			struct vec2 pos, scale;
			obs_data_get_vec2(entry, "pos", &pos);
			obs_data_get_vec2(entry, "scale", &scale);
			/* The getter nudges pixels to a half; the save does not. */
			if (fabsf(pos.x - expected.pos.x) > 0.5f || fabsf(pos.y - expected.pos.y) > 0.5f) {
				fprintf(stderr, "save pos: expected %f,%f, got %f,%f\n", expected.pos.x, expected.pos.y,
					pos.x, pos.y);
				fail();
			}
			assert_vec2_near(&scale, &expected.scale, "save scale");
			assert_near(obs_data_get_double(entry, "rot"), expected.rot, "save rot");
			found = true;
		}
		obs_data_release(entry);
	}
	assert_true(found);

	obs_data_array_release(items);
	obs_data_release(settings);
	free_fixture(&f);
}

/* obs_sceneitem_group_add_item(): the values stay, now counted from the
 * group. */
static void check_add(bool absolute)
{
	set_absolute_coordinates(absolute);
	struct fixture f;
	make_fixture(&f, "add");
	transform_group(&f);
	obs_sceneitem_t *c = add_box(f.scene, named("add", "c"), 900.0f, 600.0f, 0.5f, 2.0f, 30.0f);
	struct xform c_before = xform_of(c);

	obs_sceneitem_group_add_item(f.group, c);

	struct xform after = xform_of(c);
	assert_vec2_near(&after.scale, &c_before.scale, "add scale");
	assert_near(after.rot, c_before.rot, "add rot");

	/* Taken back out, it gets the group's rotation and scale again. */
	obs_sceneitem_group_remove_item(f.group, c);
	struct xform back = xform_of(c);
	assert_near(back.rot, c_before.rot + GROUP_ROT, "add back rot");
	assert_near(back.scale.x, c_before.scale.x * GROUP_SCALE, "add back scale x");
	assert_near(back.scale.y, c_before.scale.y * GROUP_SCALE, "add back scale y");

	free_fixture(&f);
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

BOTH_COORDINATES(insert)
BOTH_COORDINATES(remove)
BOTH_COORDINATES(ungroup)
BOTH_COORDINATES(save)
BOTH_COORDINATES(add)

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
		cmocka_unit_test(insert_relative),  cmocka_unit_test(insert_absolute),
		cmocka_unit_test(remove_relative),  cmocka_unit_test(remove_absolute),
		cmocka_unit_test(ungroup_relative), cmocka_unit_test(ungroup_absolute),
		cmocka_unit_test(save_relative),    cmocka_unit_test(save_absolute),
		cmocka_unit_test(add_relative),     cmocka_unit_test(add_absolute),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
