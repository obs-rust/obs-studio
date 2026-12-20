/* Characterizes duplicate_item_data() (libobs/obs-scenes-duplicate-item-data.c.h,
 * #7262), which copies one scene item's state onto another, through the two
 * public calls that run it, on real scenes of a started libobs (no graphics):
 *
 *   - obs_scene_duplicate() copies each item with no hotkeys and no deferred
 *     update: a hidden item's copy is hidden, a visible one's is visible; the
 *     selection, position, rotation, scale, alignment, scale filter,
 *     blending, bounds, bounds crop, crop and lock are the source item's; each
 *     show and hide transition is a new private transition of the same type
 *     and name, a missing one stays missing, and both durations are copied;
 *     the private settings are applied; the copy's own visibility hotkeys get
 *     none of the source item's bindings;
 *   - obs_sceneitem_group_ungroup() copies each grouped item onto its new
 *     scene item with hotkeys: the new item's show and hide hotkeys, named
 *     after its own id, carry the grouped item's bindings; the lock goes
 *     through obs_sceneitem_set_locked(), so the scene signals "item_locked"
 *     once for a locked item and not at all for an unlocked one; the
 *     visibility, crop, transitions and private settings come along as in a
 *     duplicate;
 *   - in a private scene the ungroup copies the same state and registers no
 *     hotkeys for the new item.
 *
 * Public API only. obs_startup() needs a display on Linux (run under
 * xvfb-run); the cases skip without one. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <obs-hotkey.h>

#define BOX_ID "scene_duplicate_item_data_box"
#define FADE_ID "scene_duplicate_item_data_fade"

static bool obs_up;

static const char *box_name(void *type_data)
{
	(void)type_data;
	return "box";
}

static const char *fade_name(void *type_data)
{
	(void)type_data;
	return "fade";
}

static void *plain_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void plain_destroy(void *data)
{
	(void)data;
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

/* ---- hotkeys --------------------------------------------------------- */

struct key_lookup {
	char name[96];
	void *registerer;
	obs_hotkey_id id;
	unsigned count;
};

static bool find_key(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	struct key_lookup *lookup = data;
	if (obs_hotkey_get_registerer_type(key) != OBS_HOTKEY_REGISTERER_SOURCE ||
	    strcmp(obs_hotkey_get_name(key), lookup->name) != 0)
		return true;

	/* A source's hotkeys hold a weak reference to it. */
	obs_source_t *registerer = obs_weak_source_get_source(obs_hotkey_get_registerer(key));
	if (registerer == lookup->registerer) {
		lookup->id = id;
		lookup->count++;
	}
	obs_source_release(registerer);
	return true;
}

/* The scene's show or hide hotkey for `item`: its id, and how many there
 * are (0 or 1). */
static struct key_lookup item_key(obs_scene_t *scene, obs_sceneitem_t *item, bool show)
{
	struct key_lookup lookup;
	memset(&lookup, 0, sizeof(lookup));
	snprintf(lookup.name, sizeof(lookup.name), "libobs.%s_scene_item.%lld", show ? "show" : "hide",
		 (long long)obs_sceneitem_get_id(item));
	lookup.registerer = obs_scene_get_source(scene);
	lookup.id = OBS_INVALID_HOTKEY_ID;
	obs_enum_hotkeys(find_key, &lookup);
	return lookup;
}

struct binding_lookup {
	obs_hotkey_id id;
	obs_key_t keys[4];
	unsigned count;
};

static bool find_binding(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	(void)idx;
	struct binding_lookup *lookup = data;
	if (obs_hotkey_binding_get_hotkey_id(binding) == lookup->id) {
		if (lookup->count < 4)
			lookup->keys[lookup->count] = obs_hotkey_binding_get_key_combination(binding).key;
		lookup->count++;
	}
	return true;
}

static struct binding_lookup bindings_of(obs_hotkey_id id)
{
	struct binding_lookup lookup = {id, {OBS_KEY_NONE}, 0};
	obs_enum_hotkey_bindings(find_binding, &lookup);
	return lookup;
}

static void bind(obs_hotkey_id id, const char *key)
{
	obs_data_array_t *array = obs_data_array_create();
	obs_data_t *binding = obs_data_create();
	obs_data_set_string(binding, "key", key);
	obs_data_array_push_back(array, binding);
	obs_data_release(binding);
	obs_hotkey_load(id, array);
	obs_data_array_release(array);
}

/* ---- the item under test --------------------------------------------- */

static obs_sceneitem_t *add_box(obs_scene_t *scene, const char *name)
{
	obs_source_t *box = obs_source_create(BOX_ID, name, NULL, NULL);
	assert_non_null(box);
	obs_sceneitem_t *item = obs_scene_add(scene, box);
	assert_non_null(item);
	obs_source_release(box);
	return item;
}

static obs_source_t *make_fade(const char *name)
{
	obs_source_t *fade = obs_source_create(FADE_ID, name, NULL, NULL);
	assert_non_null(fade);
	return fade;
}

/* Every copied field set away from its default. `full` adds the hide
 * transition, the lock and the hidden state. */
static void dress(obs_sceneitem_t *item, const char *tag, bool full)
{
	char name[64];

	struct vec2 pos = {123.0f, 45.0f};
	struct vec2 scale = {1.5f, 0.75f};
	struct vec2 bounds = {320.0f, 200.0f};
	struct obs_sceneitem_crop crop = {1, 2, 3, 4};

	obs_sceneitem_select(item, true);
	obs_sceneitem_set_pos(item, &pos);
	obs_sceneitem_set_rot(item, 33.0f);
	obs_sceneitem_set_scale(item, &scale);
	obs_sceneitem_set_alignment(item, OBS_ALIGN_TOP | OBS_ALIGN_RIGHT);
	obs_sceneitem_set_scale_filter(item, OBS_SCALE_LANCZOS);
	obs_sceneitem_set_blending_method(item, OBS_BLEND_METHOD_SRGB_OFF);
	obs_sceneitem_set_blending_mode(item, OBS_BLEND_ADDITIVE);
	obs_sceneitem_set_bounds_type(item, OBS_BOUNDS_SCALE_INNER);
	obs_sceneitem_set_bounds_alignment(item, OBS_ALIGN_BOTTOM);
	obs_sceneitem_set_bounds(item, &bounds);
	obs_sceneitem_set_bounds_crop(item, true);
	obs_sceneitem_set_crop(item, &crop);

	snprintf(name, sizeof(name), "%s show fade", tag);
	obs_source_t *show = make_fade(name);
	obs_sceneitem_set_transition(item, true, show);
	obs_source_release(show);
	obs_sceneitem_set_transition_duration(item, true, 250);
	obs_sceneitem_set_transition_duration(item, false, 750);

	obs_data_t *priv = obs_sceneitem_get_private_settings(item);
	obs_data_set_string(priv, "tag", tag);
	obs_data_set_int(priv, "answer", 42);
	obs_data_release(priv);

	if (full) {
		snprintf(name, sizeof(name), "%s hide fade", tag);
		obs_source_t *hide = make_fade(name);
		obs_sceneitem_set_transition(item, false, hide);
		obs_source_release(hide);
		obs_sceneitem_set_locked(item, true);
		obs_sceneitem_set_visible(item, false);
	}
}

static void assert_near(double actual, double expected, const char *what)
{
	double diff = actual > expected ? actual - expected : expected - actual;
	if (diff > 0.001) {
		fprintf(stderr, "%s: expected %f, got %f\n", what, expected, actual);
		fail();
	}
}

/* A copied transition is a new private source of the same type and name. */
static void assert_transition_copied(obs_sceneitem_t *copy, obs_sceneitem_t *src, bool show)
{
	obs_source_t *from = obs_sceneitem_get_transition(src, show);
	obs_source_t *to = obs_sceneitem_get_transition(copy, show);
	if (!from) {
		assert_null(to);
		return;
	}
	assert_non_null(to);
	assert_ptr_not_equal(to, from);
	assert_string_equal(obs_source_get_id(to), FADE_ID);
	assert_string_equal(obs_source_get_name(to), obs_source_get_name(from));
	assert_true(obs_obj_is_private(to));
}

/* The state a duplicate shares with its source item, apart from the position,
 * scale and rotation (an ungroup moves those out of the group), and the
 * visibility: an ungroup destroys the group scene, which hides the old items,
 * so callers check the copy's visibility against the value they set. */
static void assert_state_copied(obs_sceneitem_t *copy, obs_sceneitem_t *src)
{
	assert_int_equal(obs_sceneitem_selected(copy), obs_sceneitem_selected(src));
	assert_int_equal(obs_sceneitem_get_alignment(copy), obs_sceneitem_get_alignment(src));
	assert_int_equal(obs_sceneitem_get_scale_filter(copy), obs_sceneitem_get_scale_filter(src));
	assert_int_equal(obs_sceneitem_get_blending_method(copy), obs_sceneitem_get_blending_method(src));
	assert_int_equal(obs_sceneitem_get_blending_mode(copy), obs_sceneitem_get_blending_mode(src));
	assert_int_equal(obs_sceneitem_get_bounds_type(copy), obs_sceneitem_get_bounds_type(src));
	assert_int_equal(obs_sceneitem_get_bounds_alignment(copy), obs_sceneitem_get_bounds_alignment(src));
	assert_int_equal(obs_sceneitem_get_bounds_crop(copy), obs_sceneitem_get_bounds_crop(src));
	assert_int_equal(obs_sceneitem_locked(copy), obs_sceneitem_locked(src));

	struct vec2 a, b;
	obs_sceneitem_get_bounds(copy, &a);
	obs_sceneitem_get_bounds(src, &b);
	assert_near(a.x, b.x, "bounds x");
	assert_near(a.y, b.y, "bounds y");

	struct obs_sceneitem_crop ca, cb;
	obs_sceneitem_get_crop(copy, &ca);
	obs_sceneitem_get_crop(src, &cb);
	assert_int_equal(ca.left, cb.left);
	assert_int_equal(ca.top, cb.top);
	assert_int_equal(ca.right, cb.right);
	assert_int_equal(ca.bottom, cb.bottom);

	assert_transition_copied(copy, src, true);
	assert_transition_copied(copy, src, false);
	assert_int_equal(obs_sceneitem_get_transition_duration(copy, true),
			 obs_sceneitem_get_transition_duration(src, true));
	assert_int_equal(obs_sceneitem_get_transition_duration(copy, false),
			 obs_sceneitem_get_transition_duration(src, false));

	obs_data_t *pa = obs_sceneitem_get_private_settings(copy);
	obs_data_t *pb = obs_sceneitem_get_private_settings(src);
	assert_string_equal(obs_data_get_string(pa, "tag"), obs_data_get_string(pb, "tag"));
	assert_int_equal(obs_data_get_int(pa, "answer"), 42);
	obs_data_release(pa);
	obs_data_release(pb);
}

/* The state dress() set, checked on an ungroup's copy without reading the
 * grouped item back: the ungroup removes the old items, which deselects them
 * and releases their transitions, possibly before it returns. */
static void assert_state_dressed(obs_sceneitem_t *copy, const char *tag, bool full)
{
	char name[64];

	assert_true(obs_sceneitem_selected(copy));
	assert_int_equal(obs_sceneitem_get_alignment(copy), OBS_ALIGN_TOP | OBS_ALIGN_RIGHT);
	assert_int_equal(obs_sceneitem_get_scale_filter(copy), OBS_SCALE_LANCZOS);
	assert_int_equal(obs_sceneitem_get_blending_method(copy), OBS_BLEND_METHOD_SRGB_OFF);
	assert_int_equal(obs_sceneitem_get_blending_mode(copy), OBS_BLEND_ADDITIVE);
	assert_int_equal(obs_sceneitem_get_bounds_type(copy), OBS_BOUNDS_SCALE_INNER);
	assert_int_equal(obs_sceneitem_get_bounds_alignment(copy), OBS_ALIGN_BOTTOM);
	assert_true(obs_sceneitem_get_bounds_crop(copy));
	assert_int_equal(obs_sceneitem_locked(copy), full);

	struct vec2 bounds;
	obs_sceneitem_get_bounds(copy, &bounds);
	assert_near(bounds.x, 320.0, "bounds x");
	assert_near(bounds.y, 200.0, "bounds y");

	struct obs_sceneitem_crop crop;
	obs_sceneitem_get_crop(copy, &crop);
	assert_int_equal(crop.left, 1);
	assert_int_equal(crop.top, 2);
	assert_int_equal(crop.right, 3);
	assert_int_equal(crop.bottom, 4);

	obs_source_t *show = obs_sceneitem_get_transition(copy, true);
	assert_non_null(show);
	snprintf(name, sizeof(name), "%s show fade", tag);
	assert_string_equal(obs_source_get_id(show), FADE_ID);
	assert_string_equal(obs_source_get_name(show), name);
	assert_true(obs_obj_is_private(show));

	obs_source_t *hide = obs_sceneitem_get_transition(copy, false);
	if (full) {
		assert_non_null(hide);
		snprintf(name, sizeof(name), "%s hide fade", tag);
		assert_string_equal(obs_source_get_id(hide), FADE_ID);
		assert_string_equal(obs_source_get_name(hide), name);
		assert_true(obs_obj_is_private(hide));
	} else {
		assert_null(hide);
	}

	assert_int_equal(obs_sceneitem_get_transition_duration(copy, true), 250);
	assert_int_equal(obs_sceneitem_get_transition_duration(copy, false), 750);

	obs_data_t *priv = obs_sceneitem_get_private_settings(copy);
	assert_string_equal(obs_data_get_string(priv, "tag"), tag);
	assert_int_equal(obs_data_get_int(priv, "answer"), 42);
	obs_data_release(priv);
}

static void assert_xform_copied(obs_sceneitem_t *copy, obs_sceneitem_t *src)
{
	struct vec2 a, b;
	obs_sceneitem_get_pos(copy, &a);
	obs_sceneitem_get_pos(src, &b);
	assert_near(a.x, b.x, "pos x");
	assert_near(a.y, b.y, "pos y");
	obs_sceneitem_get_scale(copy, &a);
	obs_sceneitem_get_scale(src, &b);
	assert_near(a.x, b.x, "scale x");
	assert_near(a.y, b.y, "scale y");
	assert_near(obs_sceneitem_get_rot(copy), obs_sceneitem_get_rot(src), "rot");
}

struct nth {
	size_t n;
	obs_sceneitem_t *item;
};

static bool find_nth(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct nth *f = param;
	if (f->n-- == 0) {
		f->item = item;
		return false;
	}
	return true;
}

static obs_sceneitem_t *item_at(obs_scene_t *scene, size_t n)
{
	struct nth f = {n, NULL};
	obs_scene_enum_items(scene, find_nth, &f);
	assert_non_null(f.item);
	return f.item;
}

/* ---- obs_scene_duplicate() -------------------------------------------- */

/* Item 0 fully dressed (hidden, locked, both transitions), item 1 visible
 * with only a show transition; both with hotkey bindings. */
static void duplicate_copies_state_without_hotkeys(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create("dup scene");
	obs_sceneitem_t *full = add_box(scene, "dup full");
	obs_sceneitem_t *half = add_box(scene, "dup half");
	dress(full, "dup full", true);
	dress(half, "dup half", false);
	bind(item_key(scene, full, true).id, "OBS_KEY_A");
	bind(item_key(scene, full, false).id, "OBS_KEY_B");

	obs_scene_t *copy = obs_scene_duplicate(scene, "dup copy", OBS_SCENE_DUP_REFS);
	assert_non_null(copy);
	obs_sceneitem_t *full_copy = item_at(copy, 0);
	obs_sceneitem_t *half_copy = item_at(copy, 1);

	assert_false(obs_sceneitem_visible(full_copy));
	assert_true(obs_sceneitem_visible(half_copy));
	assert_true(obs_sceneitem_locked(full_copy));
	assert_false(obs_sceneitem_locked(half_copy));
	assert_null(obs_sceneitem_get_transition(half_copy, false));
	assert_state_copied(full_copy, full);
	assert_state_copied(half_copy, half);
	assert_xform_copied(full_copy, full);
	assert_xform_copied(half_copy, half);

	/* The copy's own pair, named after its id, has no bindings. */
	struct key_lookup show = item_key(copy, full_copy, true);
	struct key_lookup hide = item_key(copy, full_copy, false);
	assert_int_equal(show.count, 1);
	assert_int_equal(hide.count, 1);
	assert_int_equal(bindings_of(show.id).count, 0);
	assert_int_equal(bindings_of(hide.id).count, 0);
	/* The source item's are untouched. */
	assert_int_equal(bindings_of(item_key(scene, full, true).id).count, 1);

	obs_scene_release(copy);
	obs_scene_release(scene);
	drain();
}

/* ---- obs_sceneitem_group_ungroup() ------------------------------------ */

struct lock_signals {
	unsigned count;
	obs_sceneitem_t *item;
	bool locked;
};

static void on_item_locked(void *data, calldata_t *cd)
{
	struct lock_signals *s = data;
	s->count++;
	s->item = calldata_ptr(cd, "item");
	s->locked = calldata_bool(cd, "locked");
}

/* A grouped item with bindings, ungrouped: the new item's hotkeys carry
 * them under its own id, and the lock is signalled. */
static void check_ungroup(bool private_scene)
{
	const char *tag = private_scene ? "ungroup private" : "ungroup public";
	char name[64];

	snprintf(name, sizeof(name), "%s scene", tag);
	obs_scene_t *scene = private_scene ? obs_scene_create_private(name) : obs_scene_create(name);
	snprintf(name, sizeof(name), "%s full", tag);
	obs_sceneitem_t *full = add_box(scene, name);
	snprintf(name, sizeof(name), "%s half", tag);
	obs_sceneitem_t *half = add_box(scene, name);
	snprintf(name, sizeof(name), "%s full", tag);
	dress(full, name, true);
	snprintf(name, sizeof(name), "%s half", tag);
	dress(half, name, false);

	obs_sceneitem_t *items[] = {full, half};
	snprintf(name, sizeof(name), "%s group", tag);
	obs_sceneitem_t *group = obs_scene_insert_group(scene, name, items, 2);
	assert_non_null(group);
	obs_scene_t *group_scene = obs_sceneitem_group_get_scene(group);

	/* The grouped items keep the pairs they got in the scene, registered on
	 * its source. */
	assert_ptr_equal(obs_sceneitem_get_scene(full), group_scene);
	if (!private_scene) {
		struct key_lookup key = item_key(scene, full, true);
		assert_int_equal(key.count, 1);
		bind(key.id, "OBS_KEY_A");
		key = item_key(scene, full, false);
		assert_int_equal(key.count, 1);
		bind(key.id, "OBS_KEY_B");
		key = item_key(scene, half, true);
		assert_int_equal(key.count, 1);
		bind(key.id, "OBS_KEY_C");
	}

	obs_sceneitem_addref(full);
	obs_sceneitem_addref(half);

	struct lock_signals locks = {0};
	signal_handler_t *sh = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_connect(sh, "item_locked", on_item_locked, &locks);
	obs_sceneitem_group_ungroup(group);
	signal_handler_disconnect(sh, "item_locked", on_item_locked, &locks);

	obs_sceneitem_t *full_new = item_at(scene, 0);
	obs_sceneitem_t *half_new = item_at(scene, 1);
	assert_ptr_not_equal(full_new, full);
	assert_ptr_not_equal(half_new, half);
	assert_ptr_equal(obs_sceneitem_get_source(full_new), obs_sceneitem_get_source(full));
	assert_ptr_equal(obs_sceneitem_get_source(half_new), obs_sceneitem_get_source(half));

	assert_false(obs_sceneitem_visible(full_new));
	assert_true(obs_sceneitem_visible(half_new));
	snprintf(name, sizeof(name), "%s full", tag);
	assert_state_dressed(full_new, name, true);
	snprintf(name, sizeof(name), "%s half", tag);
	assert_state_dressed(half_new, name, false);

	/* Only the locked item's lock is set, and signalled once on the scene. */
	assert_int_equal(locks.count, 1);
	assert_ptr_equal(locks.item, full_new);
	assert_true(locks.locked);

	if (private_scene) {
		assert_int_equal(item_key(scene, full_new, true).count, 0);
		assert_int_equal(item_key(scene, full_new, false).count, 0);
		assert_int_equal(item_key(scene, half_new, true).count, 0);
	} else {
		struct key_lookup show = item_key(scene, full_new, true);
		struct key_lookup hide = item_key(scene, full_new, false);
		assert_int_equal(show.count, 1);
		assert_int_equal(hide.count, 1);
		struct binding_lookup b = bindings_of(show.id);
		assert_int_equal(b.count, 1);
		assert_int_equal(b.keys[0], OBS_KEY_A);
		b = bindings_of(hide.id);
		assert_int_equal(b.count, 1);
		assert_int_equal(b.keys[0], OBS_KEY_B);

		struct key_lookup half_show = item_key(scene, half_new, true);
		struct key_lookup half_hide = item_key(scene, half_new, false);
		b = bindings_of(half_show.id);
		assert_int_equal(b.count, 1);
		assert_int_equal(b.keys[0], OBS_KEY_C);
		assert_int_equal(bindings_of(half_hide.id).count, 0);
	}

	obs_sceneitem_release(full);
	obs_sceneitem_release(half);
	obs_scene_release(scene);
	drain();
}

static void ungroup_copies_state_and_hotkeys(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	check_ungroup(false);
}

static void private_ungroup_copies_state_without_hotkeys(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	check_ungroup(true);
}

static int setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	struct obs_source_info box = {
		.id = BOX_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = box_name,
		.create = plain_create,
		.destroy = plain_destroy,
		.get_width = box_width,
		.get_height = box_height,
	};
	obs_register_source(&box);

	struct obs_source_info fade = {
		.id = FADE_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = fade_name,
		.create = plain_create,
		.destroy = plain_destroy,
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
		cmocka_unit_test(duplicate_copies_state_without_hotkeys),
		cmocka_unit_test(ungroup_copies_state_and_hotkeys),
		cmocka_unit_test(private_ungroup_copies_state_without_hotkeys),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
