/* Characterizes the group resize, resize_group() and resize_scene() over
 * their shared walk resize_scene_base() (libobs/obs-scene-resize.c.h, #7084),
 * on real scenes of a started libobs with a 1920x1080 canvas:
 *
 *   - a group whose last child leaves stores a 0x0 size;
 *   - a group whose children start away from its origin shifts them so the
 *     content starts at the origin, stores the content's size, and moves
 *     itself so the children stay where they were on the canvas (also when
 *     the group is scaled, turned and centre aligned);
 *   - a group with a bounding box keeps its position;
 *   - a deferred resize (obs_sceneitem_defer_group_resize_begin()) changes
 *     nothing; after obs_sceneitem_defer_group_resize_end() the next render
 *     of the scene resizes the group;
 *   - a resize on the render where the scene's size changed (its first
 *     render) shifts the children but keeps the group's position.
 *
 * obs_scene_insert_group() and obs_sceneitem_group_remove_item() resize the
 * group before they return, so only the cases after a deferral wait for a render.
 * Every case runs with relative coordinates (the default, positions stored
 * as fractions of the canvas) and with "AbsoluteCoordinates" set, which the
 * scenes and items read when they are created.
 *
 * Public API only. obs_startup() and obs_reset_video() need a display and
 * OpenGL on Linux (run under xvfb-run); the cases skip without them. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <math.h>
#include <stdio.h>

#include <obs.h>
#include <graphics/matrix4.h>
#include <util/platform.h>
#include <util/threading.h>

#define BOX_ID "scene_group_resize_box"
#define RENDER_WAIT_MS 10000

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

static void set_absolute_coordinates(bool absolute)
{
	obs_data_t *private_data = obs_get_private_data();
	obs_data_set_bool(private_data, "AbsoluteCoordinates", absolute);
	obs_data_release(private_data);
}

static void assert_near(float actual, float expected, const char *what)
{
	if (fabsf(actual - expected) > 0.01f) {
		fprintf(stderr, "%s: expected %f, got %f\n", what, (double)expected, (double)actual);
		fail();
	}
}

static void assert_pos(obs_sceneitem_t *item, float x, float y, const char *what)
{
	struct vec2 pos;
	obs_sceneitem_get_pos(item, &pos);
	assert_near(pos.x, x, what);
	assert_near(pos.y, y, what);
}

static void assert_group_size(obs_sceneitem_t *group, uint32_t cx, uint32_t cy)
{
	obs_source_t *source = obs_sceneitem_get_source(group);
	assert_int_equal(obs_source_get_width(source), cx);
	assert_int_equal(obs_source_get_height(source), cy);
}

/* After a render: the render recomputes every item's transform, and with
 * relative coordinates the content's extent can come out a hair over a
 * whole pixel, which the stored size rounds up. */
static void assert_group_size_rendered(obs_sceneitem_t *group, uint32_t cx, uint32_t cy)
{
	obs_source_t *source = obs_sceneitem_get_source(group);
	uint32_t width = obs_source_get_width(source);
	uint32_t height = obs_source_get_height(source);
	if (width < cx || width > cx + 1 || height < cy || height > cy + 1) {
		fprintf(stderr, "group size %ux%u, expected %ux%u (+1)\n", width, height, cx, cy);
		fail();
	}
}

/* Three corners of a child's box on the canvas: (0, 0), (1, 0) and (0, 1)
 * of its box transform, through its group's draw transform. */
struct corners {
	struct vec3 p[3];
};

static struct corners on_canvas(obs_sceneitem_t *group, obs_sceneitem_t *child)
{
	struct matrix4 box, draw;
	struct corners c;

	obs_sceneitem_get_box_transform(child, &box);
	obs_sceneitem_get_draw_transform(group, &draw);
	vec3_set(&c.p[0], 0.0f, 0.0f, 0.0f);
	vec3_set(&c.p[1], 1.0f, 0.0f, 0.0f);
	vec3_set(&c.p[2], 0.0f, 1.0f, 0.0f);
	for (int i = 0; i < 3; i++) {
		vec3_transform(&c.p[i], &c.p[i], &box);
		vec3_transform(&c.p[i], &c.p[i], &draw);
	}
	return c;
}

static void assert_corners(const struct corners *actual, const struct corners *expected, const char *what)
{
	for (int i = 0; i < 3; i++) {
		if (fabsf(actual->p[i].x - expected->p[i].x) > 0.05f ||
		    fabsf(actual->p[i].y - expected->p[i].y) > 0.05f) {
			fprintf(stderr, "%s: corner %d moved from (%.3f, %.3f) to (%.3f, %.3f) on the canvas\n", what,
				i, (double)expected->p[i].x, (double)expected->p[i].y, (double)actual->p[i].x,
				(double)actual->p[i].y);
			fail();
		}
	}
}

/* A scene holding a group of two 100x50 boxes, first at (700, 400) and
 * second at (1000, 600) on the canvas. */
struct fixture {
	obs_scene_t *scene;
	obs_source_t *boxes[2];
	obs_sceneitem_t *items[2];
	obs_sceneitem_t *group;
};

static void make_fixture(struct fixture *f, bool absolute)
{
	set_absolute_coordinates(absolute);
	f->scene = obs_scene_create_private("group resize");
	assert_non_null(f->scene);
	const struct vec2 at[2] = {{700.0f, 400.0f}, {1000.0f, 600.0f}};
	for (int i = 0; i < 2; i++) {
		f->boxes[i] = obs_source_create_private(BOX_ID, i ? "box 2" : "box 1", NULL);
		assert_non_null(f->boxes[i]);
		f->items[i] = obs_scene_add(f->scene, f->boxes[i]);
		assert_non_null(f->items[i]);
		obs_sceneitem_set_pos(f->items[i], &at[i]);
		obs_sceneitem_force_update_transform(f->items[i]);
	}
	f->group = obs_scene_insert_group(f->scene, "group", f->items, 2);
	assert_non_null(f->group);
}

static void free_fixture(struct fixture *f)
{
	obs_set_output_source(0, NULL);
	obs_scene_release(f->scene);
	for (int i = 0; i < 2; i++)
		obs_source_release(f->boxes[i]);
	drain();
	set_absolute_coordinates(false);
}

/* obs_scene_insert_group(): the children, at (700, 400) and (1000, 600) on
 * the canvas, move to the group's origin, the group to (700, 400). */
static void check_insert_shifts_children(bool absolute)
{
	struct fixture f;
	make_fixture(&f, absolute);

	assert_pos(f.group, 700.0f, 400.0f, "group");
	assert_pos(f.items[0], 0.0f, 0.0f, "first child");
	assert_pos(f.items[1], 300.0f, 200.0f, "second child");
	assert_group_size(f.group, 400, 250);

	struct corners second = on_canvas(f.group, f.items[1]);
	assert_near(second.p[0].x, 1000.0f, "second child on the canvas");
	assert_near(second.p[0].y, 600.0f, "second child on the canvas");

	free_fixture(&f);
}

/* The first child leaves; the second, at (300, 200) in the group, moves to
 * the origin and the group moves to where it was on the canvas. */
static void check_remove_shifts_rest(bool absolute)
{
	struct fixture f;
	make_fixture(&f, absolute);
	struct corners before = on_canvas(f.group, f.items[1]);

	obs_sceneitem_group_remove_item(f.group, f.items[0]);

	assert_pos(f.items[1], 0.0f, 0.0f, "second child");
	assert_pos(f.group, 1000.0f, 600.0f, "group");
	assert_group_size(f.group, 100, 50);
	struct corners after = on_canvas(f.group, f.items[1]);
	assert_corners(&after, &before, "second child");

	free_fixture(&f);
}

/* The same with the group scaled, turned and centre aligned: the group's
 * new position is measured with its new draw transform, so the child stays
 * where it was. */
static void check_transformed_group_keeps_child(bool absolute)
{
	struct fixture f;
	make_fixture(&f, absolute);
	const struct vec2 scale = {1.5f, 2.0f};
	obs_sceneitem_set_scale(f.group, &scale);
	obs_sceneitem_set_rot(f.group, 30.0f);
	obs_sceneitem_set_alignment(f.group, OBS_ALIGN_CENTER);
	obs_sceneitem_force_update_transform(f.group);
	struct corners before = on_canvas(f.group, f.items[1]);

	obs_sceneitem_group_remove_item(f.group, f.items[0]);

	assert_pos(f.items[1], 0.0f, 0.0f, "second child");
	assert_group_size(f.group, 100, 50);
	struct corners after = on_canvas(f.group, f.items[1]);
	assert_corners(&after, &before, "second child");

	free_fixture(&f);
}

/* A group with a bounding box keeps its position; its content is shifted
 * and resized all the same. */
static void check_bounded_group_keeps_position(bool absolute)
{
	struct fixture f;
	make_fixture(&f, absolute);
	const struct vec2 bounds = {800.0f, 600.0f};
	obs_sceneitem_set_bounds_type(f.group, OBS_BOUNDS_SCALE_INNER);
	obs_sceneitem_set_bounds(f.group, &bounds);
	obs_sceneitem_force_update_transform(f.group);

	obs_sceneitem_group_remove_item(f.group, f.items[0]);

	assert_pos(f.group, 700.0f, 400.0f, "bounded group");
	assert_pos(f.items[1], 0.0f, 0.0f, "second child");
	assert_group_size(f.group, 100, 50);

	free_fixture(&f);
}

/* The last child leaves: the empty group stores 0x0 and stays where it was. */
static void check_empty_group_stores_zero(bool absolute)
{
	struct fixture f;
	make_fixture(&f, absolute);

	obs_sceneitem_group_remove_item(f.group, f.items[0]);
	obs_sceneitem_group_remove_item(f.group, f.items[1]);

	assert_group_size(f.group, 0, 0);
	assert_pos(f.group, 1000.0f, 600.0f, "empty group");

	free_fixture(&f);
}

/* Main canvas renders finished so far, counted after each one. */
static volatile long renders;

static void count_render(void *param)
{
	(void)param;
	os_atomic_inc_long(&renders);
}

/* Shows the scene on the main canvas and waits until a whole render of it
 * has finished: the render after the next one to finish started after the
 * scene was set. */
static void show_and_wait_render(obs_scene_t *scene)
{
	obs_set_output_source(0, obs_scene_get_source(scene));
	long start = os_atomic_load_long(&renders);
	uint64_t begin = os_gettime_ns();
	while (os_atomic_load_long(&renders) < start + 2 &&
	       os_gettime_ns() - begin < (uint64_t)RENDER_WAIT_MS * 1000000ULL)
		os_sleep_ms(2);
	if (os_atomic_load_long(&renders) < start + 2) {
		fprintf(stderr, "the main canvas did not render within %d ms\n", RENDER_WAIT_MS);
		fail();
	}
}

/* Waits until a render resizes the group to `cx` wide. */
static void wait_group_width(obs_sceneitem_t *group, uint32_t cx)
{
	obs_source_t *group_source = obs_sceneitem_get_source(group);
	uint64_t begin = os_gettime_ns();
	while (obs_source_get_width(group_source) != cx &&
	       os_gettime_ns() - begin < (uint64_t)RENDER_WAIT_MS * 1000000ULL)
		os_sleep_ms(2);
	if (obs_source_get_width(group_source) != cx) {
		fprintf(stderr, "the group was not resized to %u wide within %d ms of the end of its deferral\n", cx,
			RENDER_WAIT_MS);
		fail();
	}
}

/* While deferred, removing a child leaves the group and the other child
 * alone; after the end of the deferral the next render of the scene resizes
 * the group, which moves so the child stays where it was. */
static void check_deferred_resize(bool absolute)
{
	struct fixture f;
	make_fixture(&f, absolute);
	/* The scene's first render sees its size change; get past it. */
	show_and_wait_render(f.scene);
	obs_source_t *group_source = obs_sceneitem_get_source(f.group);
	uint32_t cx = obs_source_get_width(group_source);
	uint32_t cy = obs_source_get_height(group_source);
	struct vec2 group_pos, child_pos;
	obs_sceneitem_get_pos(f.group, &group_pos);
	obs_sceneitem_get_pos(f.items[1], &child_pos);
	struct corners before = on_canvas(f.group, f.items[1]);

	obs_sceneitem_defer_group_resize_begin(f.group);
	obs_sceneitem_group_remove_item(f.group, f.items[0]);

	assert_group_size(f.group, cx, cy);
	assert_pos(f.group, group_pos.x, group_pos.y, "deferred group");
	assert_pos(f.items[1], child_pos.x, child_pos.y, "second child, deferred");

	obs_sceneitem_defer_group_resize_end(f.group);
	wait_group_width(f.group, 100);

	obs_set_output_source(0, NULL);
	assert_group_size_rendered(f.group, 100, 50);
	assert_pos(f.items[1], 0.0f, 0.0f, "second child");
	assert_pos(f.group, 1000.0f, 600.0f, "group");
	struct corners after = on_canvas(f.group, f.items[1]);
	assert_corners(&after, &before, "second child");

	free_fixture(&f);
}

/* A resize on the render where the scene's size changed (here its first
 * render) shifts the children but keeps the group's position. */
static void check_scene_size_change_keeps_position(bool absolute)
{
	struct fixture f;
	make_fixture(&f, absolute);

	obs_sceneitem_defer_group_resize_begin(f.group);
	obs_sceneitem_group_remove_item(f.group, f.items[0]);
	obs_sceneitem_defer_group_resize_end(f.group);
	assert_group_size(f.group, 400, 250);

	obs_set_output_source(0, obs_scene_get_source(f.scene));
	wait_group_width(f.group, 100);

	obs_set_output_source(0, NULL);
	assert_group_size_rendered(f.group, 100, 50);
	assert_pos(f.items[1], 0.0f, 0.0f, "second child");
	assert_pos(f.group, 700.0f, 400.0f, "group");

	free_fixture(&f);
}

#define BOTH_COORDINATES(name)                \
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

BOTH_COORDINATES(insert_shifts_children)
BOTH_COORDINATES(remove_shifts_rest)
BOTH_COORDINATES(transformed_group_keeps_child)
BOTH_COORDINATES(bounded_group_keeps_position)
BOTH_COORDINATES(empty_group_stores_zero)
BOTH_COORDINATES(deferred_resize)
BOTH_COORDINATES(scene_size_change_keeps_position)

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
	obs_add_main_rendered_callback(count_render, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_remove_main_rendered_callback(count_render, NULL);
		drain();
		obs_shutdown();
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(insert_shifts_children_relative),
		cmocka_unit_test(insert_shifts_children_absolute),
		cmocka_unit_test(remove_shifts_rest_relative),
		cmocka_unit_test(remove_shifts_rest_absolute),
		cmocka_unit_test(transformed_group_keeps_child_relative),
		cmocka_unit_test(transformed_group_keeps_child_absolute),
		cmocka_unit_test(bounded_group_keeps_position_relative),
		cmocka_unit_test(bounded_group_keeps_position_absolute),
		cmocka_unit_test(empty_group_stores_zero_relative),
		cmocka_unit_test(empty_group_stores_zero_absolute),
		cmocka_unit_test(deferred_resize_relative),
		cmocka_unit_test(deferred_resize_absolute),
		cmocka_unit_test(scene_size_change_keeps_position_relative),
		cmocka_unit_test(scene_size_change_keeps_position_absolute),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
