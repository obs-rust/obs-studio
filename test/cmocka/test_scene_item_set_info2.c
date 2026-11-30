/* Characterizes obs_sceneitem_set_info2() against the actual libraries, read
 * back through obs_sceneitem_get_info2() and the single getters. Stack
 * fixtures exercise the live library without OBS startup or graphics: a
 * group or detached parent defers the transform update, and a scene parent
 * updates at once through a test-owned source. Every relative value below is
 * exactly representable, so no float contraction can change it. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <errno.h>
#include <limits.h>
#include <math.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

static const uint32_t edges[] = {0,          0x80000000, 0x3f800000, 0xbf800000, 0x7f800000,
				 0xff800000, 0x7fc01234, 0xffc05678, 1,          0x7f7fffff};
#define EDGE_COUNT (sizeof(edges) / sizeof(*edges))
#define COUNT(a) (sizeof(a) / sizeof((a)[0]))

static unsigned diagnostics;

static void log_call(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
	diagnostics++;
}

static float bits_float(uint32_t bits)
{
	float value;
	memcpy(&value, &bits, sizeof(value));
	return value;
}

static void set_bits(struct vec2 *v, uint32_t x, uint32_t y)
{
	v->x = bits_float(x);
	v->y = bits_float(y);
}

/* Another thread can take the parent's (recursive) video mutex: the setter
 * released it. */
static void *try_lock(void *data)
{
	pthread_mutex_t *mutex = data;
	if (pthread_mutex_trylock(mutex))
		return mutex;
	pthread_mutex_unlock(mutex);
	return NULL;
}

static void assert_unlocked(struct obs_scene *scene)
{
	pthread_t thread;
	void *held = NULL;
	assert_int_equal(pthread_create(&thread, NULL, try_lock, &scene->video_mutex), 0);
	assert_int_equal(pthread_join(thread, &held), 0);
	assert_null(held);
}

static void null_arguments(void **state)
{
	(void)state;
	struct obs_scene scene = {0};
	scene.is_group = true;
	assert_int_equal(pthread_mutex_init_recursive(&scene.video_mutex), 0);

	struct obs_transform_info info, info_before;
	memset(&info, 0x5a, sizeof(info));
	memcpy(&info_before, &info, sizeof(info));

	diagnostics = 0;
	base_set_log_handler(log_call, NULL);
	obs_sceneitem_set_info2(NULL, NULL);
	obs_sceneitem_set_info2(NULL, &info);

	/* A NULL info is ignored for a live item too: nothing written, no
	 * update, and the lock is free afterwards. */
	for (unsigned parented = 0; parented < 2; parented++) {
		struct obs_scene_item item;
		memset(&item, 0xa5, sizeof(item));
		item.parent = parented ? &scene : NULL;
		item.update_transform = false;
		item.defer_update = 0;
		unsigned char before[sizeof(item)];
		memcpy(before, &item, sizeof(item));
		obs_sceneitem_set_info2(&item, NULL);
		assert_memory_equal(&item, before, sizeof(item));
	}
	base_set_log_handler(NULL, NULL);
	assert_int_equal(diagnostics, 0);
	assert_memory_equal(&info, &info_before, sizeof(info));
	assert_unlocked(&scene);
	assert_int_equal(pthread_mutex_destroy(&scene.video_mutex), 0);
}

/* A bounds type outside the enum is stored as OBS_BOUNDS_NONE (#2281);
 * the enum widens to int64_t, signed or not by compiler. */
static enum obs_bounds_type valid_type(int64_t type)
{
	if (type < OBS_BOUNDS_NONE || type > OBS_BOUNDS_MAX_ONLY)
		return OBS_BOUNDS_NONE;
	return (enum obs_bounds_type)type;
}

/* What obs_sceneitem_set_info2() stores for an item with absolute
 * coordinates, written field by field so the padding stays as it was. */
static void expected_absolute(struct obs_scene_item *item, const struct obs_transform_info *info)
{
	item->pos = info->pos;
	item->bounds = info->bounds;
	if (isfinite(info->scale.x) && isfinite(info->scale.y))
		item->scale = info->scale;
	item->rot = info->rot;
	item->align = info->alignment;
	item->bounds_type = valid_type(info->bounds_type);
	item->bounds_align = info->bounds_alignment;
	item->crop_to_bounds = info->crop_to_bounds;
}

static void check_getters(struct obs_scene_item *item)
{
	struct obs_transform_info out;
	memset(&out, 0x5a, sizeof(out));
	obs_sceneitem_get_info2(item, &out);
	assert_memory_equal(&out.pos, &item->pos, sizeof(out.pos));
	assert_memory_equal(&out.scale, &item->scale, sizeof(out.scale));
	assert_memory_equal(&out.bounds, &item->bounds, sizeof(out.bounds));
	assert_memory_equal(&out.rot, &item->rot, sizeof(out.rot));
	assert_int_equal(out.alignment, item->align);
	assert_int_equal(out.bounds_type, item->bounds_type);
	assert_int_equal(out.bounds_alignment, item->bounds_align);
	assert_int_equal(out.crop_to_bounds, item->crop_to_bounds);

	struct vec2 v;
	obs_sceneitem_get_pos(item, &v);
	assert_memory_equal(&v, &item->pos, sizeof(v));
	obs_sceneitem_get_scale(item, &v);
	assert_memory_equal(&v, &item->scale, sizeof(v));
	obs_sceneitem_get_bounds(item, &v);
	assert_memory_equal(&v, &item->bounds, sizeof(v));
	float rot = obs_sceneitem_get_rot(item);
	assert_memory_equal(&rot, &item->rot, sizeof(rot));
	assert_int_equal(obs_sceneitem_get_alignment(item), item->align);
	assert_int_equal(obs_sceneitem_get_bounds_type(item), item->bounds_type);
	assert_int_equal(obs_sceneitem_get_bounds_alignment(item), item->bounds_align);
	assert_int_equal(obs_sceneitem_get_bounds_crop(item), item->crop_to_bounds);
}

/* Bounds types, valid and not; an invalid one is stored as OBS_BOUNDS_NONE
 * (characterized, #2281). */
static const int64_t bounds_types[] = {OBS_BOUNDS_NONE,
				       OBS_BOUNDS_STRETCH,
				       OBS_BOUNDS_SCALE_INNER,
				       OBS_BOUNDS_SCALE_OUTER,
				       OBS_BOUNDS_SCALE_TO_WIDTH,
				       OBS_BOUNDS_SCALE_TO_HEIGHT,
				       OBS_BOUNDS_MAX_ONLY,
				       OBS_BOUNDS_MAX_ONLY + 1,
				       -1,
				       INT_MAX,
				       INT_MIN};

static void absolute_every_field(void **state)
{
	(void)state;
	struct obs_scene scene = {0};
	scene.is_group = true;
	assert_int_equal(pthread_mutex_init_recursive(&scene.video_mutex), 0);
	for (unsigned parented = 0; parented < 2; parented++) {
		for (size_t i = 0; i < EDGE_COUNT; i++) {
			for (size_t j = 0; j < EDGE_COUNT; j++) {
				struct obs_scene_item item;
				memset(&item, 0xa5, sizeof(item));
				item.parent = parented ? &scene : NULL;
				item.absolute_coordinates = true;
				item.update_transform = false;
				item.defer_update = 0;
				item.crop_to_bounds = (i & 1) != 0;

				struct obs_transform_info info;
				memset(&info, 0x5a, sizeof(info));
				set_bits(&info.pos, edges[i], edges[(i + 1) % EDGE_COUNT]);
				info.rot = bits_float(edges[(i + 2) % EDGE_COUNT]);
				/* Every pair of edges, finite or not, for the scale. */
				set_bits(&info.scale, edges[i], edges[j]);
				info.alignment = (uint32_t)i * 0x01010101u;
				info.bounds_type = (enum obs_bounds_type)bounds_types[(i + j) % COUNT(bounds_types)];
				info.bounds_alignment = ~(uint32_t)j;
				set_bits(&info.bounds, edges[(i + 3) % EDGE_COUNT], edges[(j + 4) % EDGE_COUNT]);
				info.crop_to_bounds = (j & 1) == 0;
				struct obs_transform_info info_before;
				memcpy(&info_before, &info, sizeof(info));

				struct obs_scene_item expected;
				memcpy(&expected, &item, sizeof(item));
				expected_absolute(&expected, &info);
				expected.update_transform = true;

				obs_sceneitem_set_info2(&item, &info);
				assert_memory_equal(&item, &expected, sizeof(item));
				assert_memory_equal(&info, &info_before, sizeof(info));
				if (parented)
					assert_unlocked(&scene);
				check_getters(&item);
			}
		}
	}
	assert_int_equal(pthread_mutex_destroy(&scene.video_mutex), 0);
}

static void bounds_type_range(void **state)
{
	(void)state;
	for (size_t i = 0; i < COUNT(bounds_types); i++) {
		struct obs_scene_item item = {0};
		item.absolute_coordinates = true;
		item.bounds_type = OBS_BOUNDS_STRETCH;
		struct obs_transform_info info = {0};
		info.bounds_type = (enum obs_bounds_type)bounds_types[i];
		obs_sceneitem_set_info2(&item, &info);
		const bool valid = bounds_types[i] >= OBS_BOUNDS_NONE && bounds_types[i] <= OBS_BOUNDS_MAX_ONLY;
		assert_int_equal(item.bounds_type, valid ? (enum obs_bounds_type)bounds_types[i] : OBS_BOUNDS_NONE);
		assert_int_equal(obs_sceneitem_get_bounds_type(&item), item.bounds_type);
	}
}

static unsigned width_calls, height_calls, signals;
static obs_sceneitem_t *expected_item;

static uint32_t source_width(void *data)
{
	assert_non_null(data);
	width_calls++;
	return 16;
}

static uint32_t source_height(void *data)
{
	assert_non_null(data);
	height_calls++;
	return 8;
}

static void transformed(void *data, calldata_t *params)
{
	assert_ptr_equal(calldata_ptr(params, "item"), expected_item);
	assert_ptr_equal(calldata_ptr(params, "scene"), data);
	signals++;
}

/* The update after the unlock: a detached item or one in a group is marked
 * for the next tick; one in a scene updates at once unless its updates are
 * deferred. Unchanged values still update. */
static void update_paths(void **state)
{
	(void)state;
	struct obs_source source = {0};
	struct obs_scene scene = {.source = &source};
	source.context.data = &source;
	source.info.type = OBS_SOURCE_TYPE_INPUT;
	source.info.get_width = source_width;
	source.info.get_height = source_height;
	source.context.signals = signal_handler_create();
	assert_non_null(source.context.signals);
	assert_true(signal_handler_add(source.context.signals, "void item_transform(ptr scene, ptr item)"));
	signal_handler_connect(source.context.signals, "item_transform", transformed, &scene);
	assert_int_equal(pthread_mutex_init_recursive(&source.filter_mutex), 0);
	assert_int_equal(pthread_mutex_init_recursive(&scene.video_mutex), 0);
	const long defers[] = {-1, 0, 1, 3};
	for (unsigned path = 0; path < 3; path++) {
		for (size_t d = 0; d < COUNT(defers); d++) {
			struct obs_scene_item item = {0};
			item.parent = path == 0 ? NULL : &scene;
			scene.is_group = path == 1;
			item.source = &source;
			item.absolute_coordinates = true;
			vec2_set(&item.scale, 1.0f, 1.0f);
			item.defer_update = defers[d];
			expected_item = &item;
			struct obs_transform_info info = {0};
			vec2_set(&info.pos, 12.0f, -4.5f);
			vec2_set(&info.scale, 2.0f, 0.5f);
			vec2_set(&info.bounds, 64.0f, 32.0f);
			info.rot = 90.0f;
			info.alignment = OBS_ALIGN_LEFT | OBS_ALIGN_TOP;
			info.bounds_type = OBS_BOUNDS_NONE;
			info.bounds_alignment = OBS_ALIGN_RIGHT;
			info.crop_to_bounds = true;
			for (unsigned repeat = 0; repeat < 2; repeat++) {
				width_calls = height_calls = signals = 0;
				item.update_transform = false;
				obs_sceneitem_set_info2(&item, &info);
				assert_memory_equal(&item.pos, &info.pos, sizeof(info.pos));
				assert_memory_equal(&item.scale, &info.scale, sizeof(info.scale));
				assert_memory_equal(&item.bounds, &info.bounds, sizeof(info.bounds));
				assert_float_equal(item.rot, 90.0f, 0.0f);
				assert_int_equal(item.align, OBS_ALIGN_LEFT | OBS_ALIGN_TOP);
				assert_int_equal(item.bounds_align, OBS_ALIGN_RIGHT);
				assert_true(item.crop_to_bounds);
				/* Negative defers: characterized, not endorsed. */
				assert_int_equal(item.defer_update, defers[d]);
				assert_int_equal(item.update_transform, path != 2);
				const unsigned immediate = path == 2 && defers[d] <= 0;
				assert_int_equal(width_calls, immediate);
				assert_int_equal(height_calls, immediate);
				assert_int_equal(signals, immediate);
				if (path)
					assert_unlocked(&scene);
			}
		}
	}
	assert_int_equal(pthread_mutex_destroy(&scene.video_mutex), 0);
	assert_int_equal(pthread_mutex_destroy(&source.filter_mutex), 0);
	signal_handler_destroy(source.context.signals);
}

/* Relative coordinates on a 1920x1080 custom-size scene, scale_ref.y 2160:
 * pos (1230, 810) is (0.5, 0.5), bounds (540, -270) are (1, -0.5), and the
 * scale (-2, 0.5) doubles for a plain item (scale_ref.y / canvas_y) and is
 * kept for a group or a nested scene. A non-finite scale component leaves
 * the scale as it was; the other fields are still written. The deferred
 * update needs no source. */
static void relative_conversion(void **state)
{
	(void)state;
	struct obs_scene scene = {.custom_size = true, .cx = 1920, .cy = 1080};
	assert_int_equal(pthread_mutex_init_recursive(&scene.video_mutex), 0);
	const uint32_t scale_y[] = {0x3f000000, 0x7f800000, 0xff800000, 0x7fc01234};
	for (unsigned group = 0; group < 2; group++) {
		for (unsigned nested = 0; nested < 2; nested++) {
			for (size_t s = 0; s < COUNT(scale_y); s++) {
				for (unsigned swap = 0; swap < 2; swap++) {
					struct obs_scene_item item = {.parent = &scene, .defer_update = 1};
					item.is_group = group;
					item.is_scene = nested;
					vec2_set(&item.scale_ref, 3840.0f, 2160.0f);
					vec2_set(&item.scale, 7.0f, -7.0f);
					struct obs_transform_info info = {0};
					vec2_set(&info.pos, 1230.0f, 810.0f);
					vec2_set(&info.bounds, 540.0f, -270.0f);
					/* swap puts the (maybe non-finite) value in x. */
					info.scale.x = swap ? bits_float(scale_y[s]) : -2.0f;
					info.scale.y = swap ? -2.0f : bits_float(scale_y[s]);
					info.rot = -45.5f;
					info.alignment = 5;
					info.bounds_type = OBS_BOUNDS_SCALE_INNER;
					info.bounds_alignment = 10;
					info.crop_to_bounds = true;
					struct obs_transform_info info_before;
					memcpy(&info_before, &info, sizeof(info));

					obs_sceneitem_set_info2(&item, &info);
					assert_float_equal(item.pos.x, 0.5f, 0.0f);
					assert_float_equal(item.pos.y, 0.5f, 0.0f);
					assert_float_equal(item.bounds.x, 1.0f, 0.0f);
					assert_float_equal(item.bounds.y, -0.5f, 0.0f);
					if (s == 0) {
						const float factor = group || nested ? 1.0f : 2.0f;
						assert_float_equal(item.scale.x, (swap ? 0.5f : -2.0f) * factor, 0.0f);
						assert_float_equal(item.scale.y, (swap ? -2.0f : 0.5f) * factor, 0.0f);
					} else {
						assert_float_equal(item.scale.x, 7.0f, 0.0f);
						assert_float_equal(item.scale.y, -7.0f, 0.0f);
					}
					assert_float_equal(item.rot, -45.5f, 0.0f);
					assert_int_equal(item.align, 5);
					assert_int_equal(item.bounds_type, OBS_BOUNDS_SCALE_INNER);
					assert_int_equal(item.bounds_align, 10);
					assert_true(item.crop_to_bounds);
					assert_int_equal(item.defer_update, 1);
					assert_false(item.update_transform);
					assert_memory_equal(&info, &info_before, sizeof(info));
					assert_unlocked(&scene);
				}
			}
		}
	}
	assert_int_equal(pthread_mutex_destroy(&scene.video_mutex), 0);
}

struct info_write {
	struct obs_scene_item *item;
	const struct obs_transform_info *info;
	os_event_t *entered;
	os_event_t *finished;
};

static void *write_info(void *data)
{
	struct info_write *write = data;
	os_event_signal(write->entered);
	obs_sceneitem_set_info2(write->item, write->info);
	os_event_signal(write->finished);
	return NULL;
}

/* The fields are written under the parent's video mutex: while another
 * thread holds it, the setter writes nothing and waits. */
static void parent_video_mutex(void **state)
{
	(void)state;
	struct obs_scene scene = {0};
	scene.is_group = true;
	struct obs_scene_item item = {.parent = &scene, .absolute_coordinates = true};
	unsigned char before[sizeof(item)];
	memcpy(before, &item, sizeof(item));
	struct obs_transform_info info = {0};
	vec2_set(&info.pos, -3.0f, 5.0f);
	vec2_set(&info.scale, 2.0f, 2.0f);
	vec2_set(&info.bounds, 7.0f, -9.0f);
	info.rot = 11.0f;
	info.bounds_type = OBS_BOUNDS_STRETCH;
	info.crop_to_bounds = true;
	struct info_write write = {.item = &item, .info = &info};
	assert_int_equal(pthread_mutex_init_recursive(&scene.video_mutex), 0);
	assert_int_equal(os_event_init(&write.entered, OS_EVENT_TYPE_AUTO), 0);
	assert_int_equal(os_event_init(&write.finished, OS_EVENT_TYPE_AUTO), 0);
	assert_int_equal(pthread_mutex_lock(&scene.video_mutex), 0);
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, write_info, &write), 0);
	assert_int_equal(os_event_timedwait(write.entered, 10000), 0);
	int blocked = os_event_timedwait(write.finished, 20);
	bool early = memcmp(&item, before, sizeof(item)) != 0;
	assert_int_equal(pthread_mutex_unlock(&scene.video_mutex), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_int_equal(blocked, ETIMEDOUT);
	assert_false(early);
	assert_memory_equal(&item.pos, &info.pos, sizeof(info.pos));
	assert_memory_equal(&item.scale, &info.scale, sizeof(info.scale));
	assert_memory_equal(&item.bounds, &info.bounds, sizeof(info.bounds));
	assert_float_equal(item.rot, 11.0f, 0.0f);
	assert_int_equal(item.bounds_type, OBS_BOUNDS_STRETCH);
	assert_true(item.crop_to_bounds);
	assert_true(item.update_transform);
	os_event_destroy(write.finished);
	os_event_destroy(write.entered);
	assert_int_equal(pthread_mutex_destroy(&scene.video_mutex), 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_arguments),      cmocka_unit_test(absolute_every_field),
		cmocka_unit_test(bounds_type_range),   cmocka_unit_test(update_paths),
		cmocka_unit_test(relative_conversion), cmocka_unit_test(parent_video_mutex),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
