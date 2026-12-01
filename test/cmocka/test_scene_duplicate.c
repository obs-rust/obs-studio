/* Characterizes obs_scene_duplicate(scene, name, type), which copies a scene
 * (Studio Mode, the frontend's "Duplicate Scene", obs_source_duplicate() of a
 * scene), on real scenes of a started libobs (no graphics), for what the
 * test_scene_dup_* tests do not pin:
 *
 *   - a NULL scene gives NULL and creates nothing, for every type;
 *   - the new scene has the old one's id and canvas, the given name, is
 *     private for the PRIVATE types, and gets is_group, the stored size,
 *     custom_size, absolute_coordinates, last_width/last_height, the filters
 *     and the private settings, all before its first item is added;
 *   - the items are copied in order, with their data; REFS types share each
 *     source, COPY types copy it (a private copy keeps the source's name);
 *   - a source used by two items of a COPY is copied once and shared;
 *   - while the items are added the old scene's mutexes are free and every
 *     old item holds one more reference (the snapshot); afterwards every
 *     reference taken is released: the old items and sources are back where
 *     they were once the copy is released, and the copies are freed;
 *   - an item whose source cannot be added (a removed source) is left out,
 *     and the reference taken for it is released.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_duplicate_input"
#define FILTER_ID "scene_duplicate_filter"
#define SKIP 77
#define MAX_ITEMS 8

static const enum obs_scene_duplicate_type all_types[] = {
	OBS_SCENE_DUP_REFS,
	OBS_SCENE_DUP_COPY,
	OBS_SCENE_DUP_PRIVATE_REFS,
	OBS_SCENE_DUP_PRIVATE_COPY,
};

static bool is_private_type(enum obs_scene_duplicate_type type)
{
	return type == OBS_SCENE_DUP_PRIVATE_REFS || type == OBS_SCENE_DUP_PRIVATE_COPY;
}

static bool is_copy_type(enum obs_scene_duplicate_type type)
{
	return type == OBS_SCENE_DUP_COPY || type == OBS_SCENE_DUP_PRIVATE_COPY;
}

static void quiet_log(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
}

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "duplicate input";
}

static const char *filter_name(void *type_data)
{
	(void)type_data;
	return "duplicate filter";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void data_destroy(void *data)
{
	(void)data;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static long item_refs(obs_sceneitem_t *item)
{
	return os_atomic_load_long(&item->ref);
}

static long source_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->context.control->ref.refs);
}

/* Whether another thread can take the scene's video and audio mutexes right
 * now (both are recursive, so the calling thread always could). */
struct probe {
	obs_scene_t *scene;
	bool video_free;
	bool audio_free;
};

static void *probe_thread(void *data)
{
	struct probe *p = data;
	p->video_free = pthread_mutex_trylock(&p->scene->video_mutex) == 0;
	if (p->video_free)
		pthread_mutex_unlock(&p->scene->video_mutex);
	p->audio_free = pthread_mutex_trylock(&p->scene->audio_mutex) == 0;
	if (p->audio_free)
		pthread_mutex_unlock(&p->scene->audio_mutex);
	return NULL;
}

static bool scene_unlocked(obs_scene_t *scene)
{
	struct probe p = {.scene = scene};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, probe_thread, &p), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	return p.video_free && p.audio_free;
}

struct list {
	size_t num;
	obs_sceneitem_t *items[MAX_ITEMS];
};

static bool list_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct list *l = param;
	assert_true(l->num < MAX_ITEMS);
	l->items[l->num++] = item;
	return true;
}

static struct list list_items(obs_scene_t *scene)
{
	struct list l = {0};
	obs_scene_enum_items(scene, list_item, &l);
	return l;
}

/* The canvas holds a public copy until it is removed. */
static void release_copy(obs_scene_t *copy)
{
	obs_source_remove(obs_scene_get_source(copy));
	obs_scene_release(copy);
	drain();
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create(INPUT_ID, name, NULL, NULL);
	assert_non_null(input);
	return input;
}

static long private_int(obs_source_t *source, const char *key)
{
	obs_data_t *settings = obs_source_get_private_settings(source);
	long long value = obs_data_get_int(settings, key);
	obs_data_release(settings);
	return (long)value;
}

/* What the "item_add" handler of the copy saw, when the copy is public and
 * named `name` (a private scene sends no "source_create" to watch it by). */
struct watch {
	const char *name;
	obs_scene_t *old_scene;
	struct list old;
	obs_source_t *copy;
	int adds;
	int old_unlocked;
	int snapshot_held;
	int filters_first;
	int settings_first;
	int fields_first;
};

static void on_item_add(void *data, calldata_t *cd)
{
	struct watch *w = data;
	obs_scene_t *scene = calldata_ptr(cd, "scene");
	w->adds++;
	if (scene_unlocked(w->old_scene))
		w->old_unlocked++;

	bool held = true;
	for (size_t i = 0; i < w->old.num; i++)
		held = held && item_refs(w->old.items[i]) == 2;
	if (held)
		w->snapshot_held++;

	if (obs_source_filter_count(w->copy) == 1)
		w->filters_first++;
	if (private_int(w->copy, "kept") == 7)
		w->settings_first++;
	if (scene->absolute_coordinates && scene->last_width == 1234 && scene->last_height == 567 &&
	    os_atomic_load_bool(&scene->custom_size))
		w->fields_first++;
}

static void on_source_create(void *data, calldata_t *cd)
{
	struct watch *w = data;
	obs_source_t *source = calldata_ptr(cd, "source");
	if (!w->copy && obs_scene_from_source(source) && strcmp(obs_source_get_name(source), w->name) == 0) {
		w->copy = source;
		signal_handler_connect(obs_source_get_signal_handler(source), "item_add", on_item_add, w);
	}
}

static void watch_start(struct watch *w, const char *name, obs_scene_t *old_scene)
{
	memset(w, 0, sizeof(*w));
	w->name = name;
	w->old_scene = old_scene;
	w->old = list_items(old_scene);
	signal_handler_connect(obs_get_signal_handler(), "source_create", on_source_create, w);
}

static void watch_stop(struct watch *w)
{
	signal_handler_disconnect(obs_get_signal_handler(), "source_create", on_source_create, w);
	if (w->copy)
		signal_handler_disconnect(obs_source_get_signal_handler(w->copy), "item_add", on_item_add, w);
}

static int creates;

static void count_create(void *data, calldata_t *cd)
{
	(void)data;
	(void)cd;
	creates++;
}

static void null_scene_returns_null(void **state)
{
	(void)state;
	for (size_t t = 0; t < sizeof(all_types) / sizeof(all_types[0]); t++) {
		creates = 0;
		signal_handler_connect(obs_get_signal_handler(), "source_create", count_create, NULL);
		assert_null(obs_scene_duplicate(NULL, "dup-null", all_types[t]));
		signal_handler_disconnect(obs_get_signal_handler(), "source_create", count_create, NULL);
		assert_int_equal(creates, 0);
	}
	drain();
}

/* A scene with its fields set, one filter and one private setting. */
static obs_scene_t *fielded_scene(const char *name)
{
	obs_scene_t *scene = obs_scene_create(name);
	assert_non_null(scene);
	os_atomic_store_long(&scene->cx, 320);
	os_atomic_store_long(&scene->cy, 240);
	os_atomic_store_bool(&scene->custom_size, true);
	scene->absolute_coordinates = true;
	scene->last_width = 1234;
	scene->last_height = 567;

	obs_source_t *filter = obs_source_create_private(FILTER_ID, "dup filter", NULL);
	assert_non_null(filter);
	obs_source_filter_add(obs_scene_get_source(scene), filter);
	obs_source_release(filter);

	obs_data_t *settings = obs_source_get_private_settings(obs_scene_get_source(scene));
	obs_data_set_int(settings, "kept", 7);
	obs_data_release(settings);
	return scene;
}

static void check_fields(obs_scene_t *old_scene, obs_scene_t *copy, const char *name,
			 enum obs_scene_duplicate_type type)
{
	obs_source_t *old_source = obs_scene_get_source(old_scene);
	obs_source_t *source = obs_scene_get_source(copy);

	assert_non_null(copy);
	assert_ptr_not_equal(copy, old_scene);
	assert_string_equal(obs_source_get_id(source), "scene");
	assert_string_equal(obs_source_get_name(source), name);
	assert_int_equal(obs_obj_is_private(source), is_private_type(type));
	assert_ptr_equal(obs_scene_from_source(source), copy);

	obs_canvas_t *old_canvas = obs_source_get_canvas(old_source);
	obs_canvas_t *canvas = obs_source_get_canvas(source);
	assert_non_null(canvas);
	assert_ptr_equal(canvas, old_canvas);
	obs_canvas_release(canvas);
	obs_canvas_release(old_canvas);

	assert_false(copy->is_group);
	assert_int_equal(os_atomic_load_long(&copy->cx), 320);
	assert_int_equal(os_atomic_load_long(&copy->cy), 240);
	assert_true(os_atomic_load_bool(&copy->custom_size));
	assert_true(copy->absolute_coordinates);
	assert_int_equal(copy->last_width, 1234);
	assert_int_equal(copy->last_height, 567);

	assert_int_equal(obs_source_filter_count(source), 1);
	obs_source_t *filter = obs_source_get_filter_by_name(source, "dup filter");
	assert_non_null(filter);
	assert_string_equal(obs_source_get_id(filter), FILTER_ID);
	obs_source_release(filter);
	assert_int_equal(private_int(source, "kept"), 7);
}

/* An empty scene: the copy gets its fields and nothing else. */
static void copies_the_scene(void **state)
{
	(void)state;
	obs_scene_t *scene = fielded_scene("dup-fields");
	char name[64];

	for (size_t t = 0; t < sizeof(all_types) / sizeof(all_types[0]); t++) {
		snprintf(name, sizeof(name), "dup-fields copy %zu", t);
		obs_scene_t *copy = obs_scene_duplicate(scene, name, all_types[t]);
		check_fields(scene, copy, name, all_types[t]);
		assert_int_equal(list_items(copy).num, 0);
		assert_true(scene_unlocked(scene));
		release_copy(copy);
	}

	obs_scene_release(scene);
	drain();
}

/* Items A, B, C: the copy lists theirs in the same order, with the item data
 * (B's is set), each with one reference and the copy as its parent. */
static void items_keep_order_and_data(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("dup-items");
	obs_source_t *inputs[3] = {new_input("dup A"), new_input("dup B"), new_input("dup C")};
	for (size_t i = 0; i < 3; i++)
		assert_non_null(obs_scene_add(scene, inputs[i]));
	struct list old = list_items(scene);
	assert_int_equal(old.num, 3);

	obs_sceneitem_t *b = old.items[1];
	struct vec2 pos = {10.0f, 20.0f};
	struct obs_sceneitem_crop crop = {1, 2, 3, 4};
	obs_sceneitem_set_pos(b, &pos);
	obs_sceneitem_set_rot(b, 45.0f);
	obs_sceneitem_set_visible(b, false);
	obs_sceneitem_set_locked(b, true);
	obs_sceneitem_set_crop(b, &crop);
	obs_data_t *item_settings = obs_sceneitem_get_private_settings(b);
	obs_data_set_int(item_settings, "item", 3);
	obs_data_release(item_settings);

	char name[64];
	for (size_t t = 0; t < sizeof(all_types) / sizeof(all_types[0]); t++) {
		enum obs_scene_duplicate_type type = all_types[t];
		snprintf(name, sizeof(name), "dup-items copy %zu", t);
		obs_scene_t *copy = obs_scene_duplicate(scene, name, type);
		assert_non_null(copy);
		struct list l = list_items(copy);
		assert_int_equal(l.num, 3);

		for (size_t i = 0; i < 3; i++) {
			obs_sceneitem_t *item = l.items[i];
			obs_source_t *source = obs_sceneitem_get_source(item);
			assert_ptr_equal(obs_sceneitem_get_scene(item), copy);
			assert_int_equal(item_refs(item), 1);
			assert_int_equal(item_refs(old.items[i]), 1);
			assert_false(item->removed);
			if (is_copy_type(type)) {
				assert_ptr_not_equal(source, inputs[i]);
				assert_string_equal(obs_source_get_id(source), INPUT_ID);
				assert_int_equal(obs_obj_is_private(source), is_private_type(type));
				if (is_private_type(type))
					assert_string_equal(obs_source_get_name(source),
							    obs_source_get_name(inputs[i]));
				else
					assert_string_not_equal(obs_source_get_name(source),
								obs_source_get_name(inputs[i]));
			} else {
				assert_ptr_equal(source, inputs[i]);
			}
			assert_int_equal(obs_sceneitem_visible(item), i != 1);
			assert_int_equal(obs_sceneitem_locked(item), i == 1);
		}

		struct obs_sceneitem_crop got_crop;
		obs_sceneitem_get_crop(l.items[1], &got_crop);
		assert_true(l.items[1]->pos.x == b->pos.x && l.items[1]->pos.y == b->pos.y);
		assert_true(b->pos.x != l.items[0]->pos.x || b->pos.y != l.items[0]->pos.y);
		assert_true(l.items[1]->rot == 45.0f);
		assert_int_equal(got_crop.left, 1);
		assert_int_equal(got_crop.top, 2);
		assert_int_equal(got_crop.right, 3);
		assert_int_equal(got_crop.bottom, 4);
		item_settings = obs_sceneitem_get_private_settings(l.items[1]);
		assert_int_equal(obs_data_get_int(item_settings, "item"), 3);
		obs_data_release(item_settings);

		release_copy(copy);
	}

	for (size_t i = 0; i < 3; i++)
		obs_source_release(inputs[i]);
	obs_scene_release(scene);
	drain();
}

/* Items A, B, A: a COPY copies A once and both of its items share that copy;
 * a REFS shares A itself. */
static void a_source_used_twice_is_copied_once(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("dup-twice");
	obs_source_t *a = new_input("dup twice A");
	obs_source_t *b = new_input("dup twice B");
	assert_non_null(obs_scene_add(scene, a));
	assert_non_null(obs_scene_add(scene, b));
	assert_non_null(obs_scene_add(scene, a));
	long a_refs = source_refs(a);
	long b_refs = source_refs(b);

	char name[64];
	for (size_t t = 0; t < sizeof(all_types) / sizeof(all_types[0]); t++) {
		enum obs_scene_duplicate_type type = all_types[t];
		snprintf(name, sizeof(name), "dup-twice copy %zu", t);
		obs_scene_t *copy = obs_scene_duplicate(scene, name, type);
		assert_non_null(copy);
		struct list l = list_items(copy);
		assert_int_equal(l.num, 3);
		obs_source_t *first = obs_sceneitem_get_source(l.items[0]);
		obs_source_t *second = obs_sceneitem_get_source(l.items[1]);
		obs_source_t *third = obs_sceneitem_get_source(l.items[2]);

		assert_ptr_equal(first, third);
		assert_ptr_not_equal(first, second);
		if (is_copy_type(type)) {
			assert_ptr_not_equal(first, a);
			assert_ptr_not_equal(second, b);
			/* the two items hold the copy, one more than the other's */
			assert_int_equal(source_refs(first), source_refs(second) + 1);
			assert_int_equal(source_refs(a), a_refs);
			assert_int_equal(source_refs(b), b_refs);
		} else {
			assert_ptr_equal(first, a);
			assert_ptr_equal(second, b);
			assert_int_equal(source_refs(a), a_refs + 2);
			assert_int_equal(source_refs(b), b_refs + 1);
		}

		release_copy(copy);
		assert_int_equal(source_refs(a), a_refs);
		assert_int_equal(source_refs(b), b_refs);
	}

	obs_source_release(a);
	obs_source_release(b);
	obs_scene_release(scene);
	drain();
}

/* While the items are added to a public copy, the old scene is unlocked, each
 * old item holds the snapshot's reference, and the copy already has its
 * fields, filter and private settings. Afterwards nothing taken is kept: the
 * old items' references are back to one and the copies are freed with the
 * copy. */
static void every_reference_is_released(void **state)
{
	(void)state;
	const enum obs_scene_duplicate_type public_types[] = {OBS_SCENE_DUP_REFS, OBS_SCENE_DUP_COPY};
	obs_scene_t *scene = fielded_scene("dup-refs");
	obs_source_t *a = new_input("dup refs A");
	obs_source_t *b = new_input("dup refs B");
	assert_non_null(obs_scene_add(scene, a));
	assert_non_null(obs_scene_add(scene, b));
	long a_refs = source_refs(a);
	long b_refs = source_refs(b);

	char name[64];
	for (size_t t = 0; t < 2; t++) {
		enum obs_scene_duplicate_type type = public_types[t];
		snprintf(name, sizeof(name), "dup-refs copy %zu", t);

		struct watch w;
		watch_start(&w, name, scene);
		obs_scene_t *copy = obs_scene_duplicate(scene, name, type);
		watch_stop(&w);

		assert_non_null(copy);
		assert_ptr_equal(w.copy, obs_scene_get_source(copy));
		assert_int_equal(w.adds, 2);
		assert_int_equal(w.old_unlocked, 2);
		assert_int_equal(w.snapshot_held, 2);
		assert_int_equal(w.filters_first, 2);
		assert_int_equal(w.settings_first, 2);
		assert_int_equal(w.fields_first, 2);

		for (size_t i = 0; i < w.old.num; i++)
			assert_int_equal(item_refs(w.old.items[i]), 1);
		assert_true(scene_unlocked(scene));

		struct list l = list_items(copy);
		assert_int_equal(l.num, 2);
		obs_weak_source_t *weak[2];
		for (size_t i = 0; i < 2; i++) {
			obs_source_t *source = obs_sceneitem_get_source(l.items[i]);
			/* a shared source gains the new item's reference only; a
			 * copy is checked below, freed with the copy */
			if (!is_copy_type(type))
				assert_int_equal(source_refs(source), (i ? b_refs : a_refs) + 1);
			weak[i] = obs_source_get_weak_source(source);
		}

		release_copy(copy);
		for (size_t i = 0; i < 2; i++) {
			obs_source_t *source = obs_weak_source_get_source(weak[i]);
			if (is_copy_type(type))
				assert_null(source);
			else
				assert_non_null(source);
			obs_source_release(source);
			obs_weak_source_release(weak[i]);
		}
		assert_int_equal(source_refs(a), a_refs);
		assert_int_equal(source_refs(b), b_refs);
	}

	obs_source_release(a);
	obs_source_release(b);
	obs_scene_release(scene);
	drain();
}

/* Items A (its source removed, so obs_scene_add() refuses it) and B: a REFS
 * copy has only B's item, and the reference taken for A is released. */
static void failed_add_releases_the_source(void **state)
{
	(void)state;
	const enum obs_scene_duplicate_type ref_types[] = {OBS_SCENE_DUP_REFS, OBS_SCENE_DUP_PRIVATE_REFS};
	obs_scene_t *scene = obs_scene_create("dup-failed");
	obs_source_t *a = new_input("dup failed A");
	obs_source_t *b = new_input("dup failed B");
	assert_non_null(obs_scene_add(scene, a));
	assert_non_null(obs_scene_add(scene, b));
	obs_source_remove(a);
	assert_int_equal(list_items(scene).num, 2);
	long a_refs = source_refs(a);
	long b_refs = source_refs(b);

	char name[64];
	for (size_t t = 0; t < 2; t++) {
		snprintf(name, sizeof(name), "dup-failed copy %zu", t);
		obs_scene_t *copy = obs_scene_duplicate(scene, name, ref_types[t]);
		assert_non_null(copy);
		struct list l = list_items(copy);
		assert_int_equal(l.num, 1);
		assert_ptr_equal(obs_sceneitem_get_source(l.items[0]), b);
		assert_int_equal(source_refs(a), a_refs);
		assert_int_equal(source_refs(b), b_refs + 1);

		release_copy(copy);
		assert_int_equal(source_refs(b), b_refs);
	}

	obs_source_release(a);
	obs_source_release(b);
	obs_scene_release(scene);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
	};
	obs_register_source(&input);
	struct obs_source_info filter = {
		.id = FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = filter_name,
		.create = data_create,
		.destroy = data_destroy,
	};
	obs_register_source(&filter);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	drain();
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_scene_returns_null),     cmocka_unit_test(copies_the_scene),
		cmocka_unit_test(items_keep_order_and_data),   cmocka_unit_test(a_source_used_twice_is_copied_once),
		cmocka_unit_test(every_reference_is_released), cmocka_unit_test(failed_add_releases_the_source),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
