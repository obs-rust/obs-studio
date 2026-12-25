/* Tier 3: the unchanged duplicate_item_data() of
 * libobs/obs-scenes-duplicate-item-data.c.h (#7262) against the Rust export
 * obs_scene_item_data_copy_run(). Both run on the same real-layout
 * destination and source items, destination scene and scene source and
 * through the same recording stand-ins for obs_sceneitem_set_visibility(),
 * obs_source_get_name(), obs_source_duplicate() (which can refuse),
 * obs_sceneitem_set_transition(), obs_source_release(),
 * obs_hotkey_pair_save() (which gives NULL or a fixture array for each
 * side), obs_hotkey_pair_load(), obs_hotkey_pair_set_names(),
 * obs_data_array_release(), obs_sceneitem_set_crop(),
 * obs_sceneitem_set_locked() and obs_data_apply(); the visibility stand-in
 * can move the destination to another scene of the other privacy, so the
 * parent read first is observed. The export goes through the production
 * adapter (libobs/obs-scenes-duplicate-item-data-fields.c.h, compiled here).
 * Each call is logged in order with its arguments; after the call every
 * field the copy writes is logged (floats and matrices as bit patterns).
 * Planted mutants of the original run through the same probe.
 *
 * Intentional difference (#7783): the adapter reads the source item's
 * transition under its parent's video lock and gives a reference, which the
 * Rust core releases after the copy is set; the original borrows it with no
 * lock. Those calls (obs_sceneitem_fields_lock(), obs_sceneitem_fields_unlock(),
 * obs_source_get_ref() and the release of the source item's transition) are
 * not traced: they are checked apart, so the traces still compare call for
 * call. Bit 2 of a probe says a reference was taken outside the lock, a
 * released transition was used again, or a reference was not given back. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SDID_TLS __declspec(thread)
#else
#define SDID_TLS _Thread_local
#endif

#define SDID_TRACE_MAX 4096

/* `struct Script` of duplicate_item_data_parity.rs. */
struct sdid_script {
	int64_t dst_id;
	int64_t src_id;
	float pos[2];
	float rot;
	float scale[2];
	uint32_t align;
	uint32_t show_duration;
	uint32_t hide_duration;
	int32_t crop[4];
	uint8_t user_visible;
	uint8_t has_show;
	uint8_t has_hide;
	/* Bit 0: the show copy is refused; bit 1: the hide copy. */
	uint8_t refuse_copy;
	uint8_t defer;
	uint8_t hotkeys;
	uint8_t private_scene;
	/* The visibility stand-in moves the destination to the other scene. */
	uint8_t reparent;
	uint8_t locked;
	uint8_t selected;
	/* Bit 0: the hotkey save gives a show array; bit 1: a hide array. */
	uint8_t saves;
	uint8_t pad[5];
};

struct sdid_world {
	struct obs_source scene_sources[2];
	struct obs_scene scenes[2];
	struct obs_scene_item dst;
	struct obs_scene_item src;
	/* 0, 1: the source item's show and hide transitions; 2 on: copies. */
	struct obs_source transitions[6];
	unsigned next_copy;
	/* Stand-ins for the hotkey arrays and private settings: never read. */
	char arrays[2];
	char settings[2];
	const struct sdid_script *script;
	/* The references the adapter holds to the source item's transitions,
	 * whether it took one, and the lock depth. */
	unsigned held[2];
	bool taken[2];
	unsigned locked;
	bool bad_ref;
	char *trace;
	size_t trace_len;
	bool overflow;
};

static SDID_TLS struct sdid_world *current;

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 1, 2)))
#endif
static void trace(const char *format, ...)
{
	struct sdid_world *w = current;
	if (w->trace_len >= SDID_TRACE_MAX - 1) {
		w->overflow = true;
		return;
	}
	va_list args;
	va_start(args, format);
	int n = vsnprintf(w->trace + w->trace_len, SDID_TRACE_MAX - w->trace_len, format, args);
	va_end(args);
	if (n < 0 || (size_t)n >= SDID_TRACE_MAX - w->trace_len) {
		w->overflow = true;
		w->trace_len = SDID_TRACE_MAX - 1;
	} else {
		w->trace_len += (size_t)n;
	}
}

static uint32_t bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return u;
}

/* FNV-1a over a matrix's bit patterns. */
static unsigned long long matrix_hash(const struct matrix4 *m)
{
	const struct vec4 *rows[4] = {&m->x, &m->y, &m->z, &m->t};
	uint64_t h = 1469598103934665603ull;
	for (int row = 0; row < 4; row++) {
		for (int col = 0; col < 4; col++) {
			h ^= bits(rows[row]->ptr[col]);
			h *= 1099511628211ull;
		}
	}
	return (unsigned long long)h;
}

static int item_index(const struct obs_scene_item *item)
{
	if (item == &current->dst)
		return 1;
	if (item == &current->src)
		return 2;
	return item ? 9 : 0;
}

static int source_index(const obs_source_t *source)
{
	for (int i = 0; i < 6; i++)
		if (source == &current->transitions[i])
			return i + 1;
	return source ? 99 : 0;
}

static int array_index(const obs_data_array_t *array)
{
	for (int i = 0; i < 2; i++)
		if (array == (const obs_data_array_t *)(const void *)&current->arrays[i])
			return i + 1;
	return array ? 9 : 0;
}

static int settings_index(const obs_data_t *data)
{
	for (int i = 0; i < 2; i++)
		if (data == (const obs_data_t *)(const void *)&current->settings[i])
			return i + 1;
	return data ? 9 : 0;
}

static int scene_index(const struct obs_scene *scene)
{
	for (int i = 0; i < 2; i++)
		if (scene == &current->scenes[i])
			return i + 1;
	return scene ? 9 : 0;
}

/* A call on the source item's transition: once its reference is given back
 * it must not be used again. The original takes none. */
static void note_use(const obs_source_t *source)
{
	int i = source_index(source);
	if ((i == 1 || i == 2) && current->taken[i - 1] && current->held[i - 1] == 0)
		current->bad_ref = true;
}

static obs_scene_t *rec_fields_lock(const obs_sceneitem_t *item)
{
	current->locked++;
	return item->parent;
}

static void rec_fields_unlock(obs_scene_t *scene)
{
	(void)scene;
	if (current->locked-- == 0)
		current->bad_ref = true;
}

static obs_source_t *rec_get_ref(obs_source_t *source)
{
	int i = source_index(source);
	if (!source)
		return NULL;
	if (!current->locked || (i != 1 && i != 2)) {
		current->bad_ref = true;
		return source;
	}
	current->taken[i - 1] = true;
	current->held[i - 1]++;
	return source;
}

static void rec_set_visibility(struct obs_scene_item *item, bool vis)
{
	trace("visibility(%d,%d);", item_index(item), vis);
	if (current->script->reparent && item == &current->dst)
		item->parent = &current->scenes[1];
}

static const char *rec_get_name(const obs_source_t *source)
{
	int i = source_index(source);
	note_use(source);
	trace("name(%d);", i);
	return i == 1 ? "show fade" : i == 2 ? "hide fade" : "other";
}

static obs_source_t *rec_duplicate(obs_source_t *source, const char *new_name, bool create_private)
{
	int i = source_index(source);
	note_use(source);
	trace("duplicate(%d,[%s],%d);", i, new_name ? new_name : "<NULL>", create_private);
	unsigned refuse = current->script->refuse_copy;
	if ((i == 1 && (refuse & 1)) || (i == 2 && (refuse & 2)) || current->next_copy >= 6)
		return NULL;
	return &current->transitions[current->next_copy++];
}

static void rec_set_transition(obs_sceneitem_t *item, bool show, obs_source_t *transition)
{
	trace("set_transition(%d,%d,%d);", item_index(item), show, source_index(transition));
	if (show)
		item->show_transition = transition;
	else
		item->hide_transition = transition;
}

static void rec_source_release(obs_source_t *source)
{
	int i = source_index(source);
	/* The source item's transitions are never released by the original:
	 * this is the adapter's reference. */
	if (i == 1 || i == 2) {
		if (current->held[i - 1] == 0)
			current->bad_ref = true;
		else
			current->held[i - 1]--;
		return;
	}
	trace("release(%d);", i);
}

static void rec_pair_save(obs_hotkey_pair_id id, obs_data_array_t **p_data0, obs_data_array_t **p_data1)
{
	trace("save(%llu);", (unsigned long long)id);
	unsigned saves = current->script->saves;
	if (p_data0)
		*p_data0 = (saves & 1) ? (obs_data_array_t *)(void *)&current->arrays[0] : NULL;
	if (p_data1)
		*p_data1 = (saves & 2) ? (obs_data_array_t *)(void *)&current->arrays[1] : NULL;
}

static void rec_pair_load(obs_hotkey_pair_id id, obs_data_array_t *data0, obs_data_array_t *data1)
{
	trace("load(%llu,%d,%d);", (unsigned long long)id, array_index(data0), array_index(data1));
}

static void rec_pair_set_names(obs_hotkey_pair_id id, const char *name0, const char *name1)
{
	trace("names(%llu,[%s],[%s]);", (unsigned long long)id, name0 ? name0 : "<NULL>", name1 ? name1 : "<NULL>");
}

static void rec_array_release(obs_data_array_t *array)
{
	trace("array_release(%d);", array_index(array));
}

static void rec_set_crop(obs_sceneitem_t *item, const struct obs_sceneitem_crop *crop)
{
	trace("crop(%d,%d,%d,%d,%d);", item_index(item), crop->left, crop->top, crop->right, crop->bottom);
	item->crop = *crop;
}

static bool rec_set_locked(obs_sceneitem_t *item, bool lock)
{
	trace("locked(%d,%d);", item_index(item), lock);
	item->locked = lock;
	return true;
}

static void rec_data_apply(obs_data_t *target, obs_data_t *apply_data)
{
	trace("apply(%d,%d);", settings_index(target), settings_index(apply_data));
}

#define obs_sceneitem_set_visibility rec_set_visibility
#define obs_source_get_name rec_get_name
#define obs_source_duplicate rec_duplicate
#define obs_sceneitem_set_transition rec_set_transition
#define obs_source_release rec_source_release
#define obs_hotkey_pair_save rec_pair_save
#define obs_hotkey_pair_load rec_pair_load
#define obs_hotkey_pair_set_names rec_pair_set_names
#define obs_data_array_release rec_array_release
#define obs_sceneitem_set_crop rec_set_crop
#define obs_sceneitem_set_locked rec_set_locked
#define obs_data_apply rec_data_apply
#define dstr_printf oracle_dstr_printf

void oracle_dstr_printf(struct dstr *dst, const char *format, ...);

/* The adapter; its own static wrapper is renamed so the original keeps its
 * name. */
#define duplicate_item_data fields_duplicate_item_data
#define obs_sceneitem_fields_lock rec_fields_lock
#define obs_sceneitem_fields_unlock rec_fields_unlock
#define obs_source_get_ref rec_get_ref
#include "libobs/obs-scenes-duplicate-item-data-fields.c.h"
#undef obs_source_get_ref
#undef obs_sceneitem_fields_unlock
#undef obs_sceneitem_fields_lock
#undef duplicate_item_data

/* The original. */
#include "libobs/obs-scenes-duplicate-item-data.c.h"

/* Planted mutants of the original, each one change. */
enum mutant {
	M_HIDE_WHEN_VISIBLE,
	M_NO_HIDE,
	M_NO_SCALE_REF,
	M_NO_BOUNDS_CROP,
	M_NO_HIDE_TRANSITION,
	M_SHOW_SET_AS_HIDE,
	M_NO_COPY_RELEASE,
	M_PUBLIC_COPY,
	M_DURATIONS_SWAPPED,
	M_HOTKEYS_IGNORE_PRIVATE,
	M_HOTKEYS_ALWAYS,
	M_NAMES_FROM_SRC_ID,
	M_PARENT_READ_LATE,
	M_LOCK_BEFORE_CROP,
	M_NO_DEFER,
	M_DEFER_ALWAYS,
	M_SETTINGS_FIRST,
	M_NO_ARRAY_RELEASE,
	M_RELEASE_BEFORE_LOAD,
	M_TRANSITIONS_BEFORE_FIELDS,
	M_COUNT,
};

static SDID_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_copy_transition(struct obs_scene_item *dst, struct obs_scene_item *src, bool show)
{
	obs_source_t *from = show ? src->show_transition : src->hide_transition;
	if (!from)
		return;
	obs_source_t *transition = obs_source_duplicate(from, obs_source_get_name(from), !MUT(M_PUBLIC_COPY));
	obs_sceneitem_set_transition(dst, MUT(M_SHOW_SET_AS_HIDE) && show ? false : show, transition);
	if (!MUT(M_NO_COPY_RELEASE))
		obs_source_release(transition);
}

static void mutant_fields(struct obs_scene_item *dst, struct obs_scene_item *src)
{
	dst->selected = src->selected;
	dst->pos = src->pos;
	dst->rot = src->rot;
	dst->scale = src->scale;
	if (!MUT(M_NO_SCALE_REF))
		dst->scale_ref = src->scale_ref;
	dst->align = src->align;
	dst->last_width = src->last_width;
	dst->last_height = src->last_height;
	dst->output_scale = src->output_scale;
	dst->scale_filter = src->scale_filter;
	dst->blend_method = src->blend_method;
	dst->blend_type = src->blend_type;
	dst->box_transform = src->box_transform;
	dst->box_scale = src->box_scale;
	dst->draw_transform = src->draw_transform;
	dst->bounds_type = src->bounds_type;
	dst->bounds_align = src->bounds_align;
	dst->bounds = src->bounds;
	dst->crop_to_bounds = src->crop_to_bounds;
	if (!MUT(M_NO_BOUNDS_CROP))
		dst->bounds_crop = src->bounds_crop;
}

static void mutant_entry(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
			 bool duplicate_hotkeys)
{
	struct obs_scene *dst_scene = dst->parent;

	if (MUT(M_TRANSITIONS_BEFORE_FIELDS)) {
		mutant_copy_transition(dst, src, true);
		mutant_copy_transition(dst, src, false);
	}

	bool visible = os_atomic_load_bool(&src->user_visible);
	if (!MUT(M_NO_HIDE) && (MUT(M_HIDE_WHEN_VISIBLE) ? visible : !visible))
		obs_sceneitem_set_visibility(dst, false);

	mutant_fields(dst, src);

	if (!MUT(M_TRANSITIONS_BEFORE_FIELDS)) {
		mutant_copy_transition(dst, src, true);
		if (!MUT(M_NO_HIDE_TRANSITION))
			mutant_copy_transition(dst, src, false);
	}
	if (MUT(M_DURATIONS_SWAPPED)) {
		dst->show_transition_duration = src->hide_transition_duration;
		dst->hide_transition_duration = src->show_transition_duration;
	} else {
		dst->show_transition_duration = src->show_transition_duration;
		dst->hide_transition_duration = src->hide_transition_duration;
	}

	if (MUT(M_PARENT_READ_LATE))
		dst_scene = dst->parent;
	bool copy = MUT(M_HOTKEYS_ALWAYS) || duplicate_hotkeys;
	if (copy && (MUT(M_HOTKEYS_IGNORE_PRIVATE) || !dst_scene->source->context.private)) {
		struct dstr show = {0};
		struct dstr hide = {0};
		obs_data_array_t *data0 = NULL;
		obs_data_array_t *data1 = NULL;

		obs_hotkey_pair_save(src->toggle_visibility, &data0, &data1);
		if (MUT(M_RELEASE_BEFORE_LOAD)) {
			obs_data_array_release(data0);
			obs_data_array_release(data1);
		}
		obs_hotkey_pair_load(dst->toggle_visibility, data0, data1);

		int64_t id = MUT(M_NAMES_FROM_SRC_ID) ? src->id : dst->id;
		dstr_printf(&show, "libobs.show_scene_item.%" PRIi64, id);
		dstr_printf(&hide, "libobs.hide_scene_item.%" PRIi64, id);
		obs_hotkey_pair_set_names(dst->toggle_visibility, show.array, hide.array);

		if (!MUT(M_NO_ARRAY_RELEASE) && !MUT(M_RELEASE_BEFORE_LOAD)) {
			obs_data_array_release(data0);
			obs_data_array_release(data1);
		}
		dstr_free(&show);
		dstr_free(&hide);
	}

	if (MUT(M_SETTINGS_FIRST))
		obs_data_apply(dst->private_settings, src->private_settings);

	if (MUT(M_LOCK_BEFORE_CROP)) {
		obs_sceneitem_set_locked(dst, src->locked);
		obs_sceneitem_set_crop(dst, &src->crop);
	} else {
		obs_sceneitem_set_crop(dst, &src->crop);
		obs_sceneitem_set_locked(dst, src->locked);
	}

	if (MUT(M_DEFER_ALWAYS) || (defer_texture_update && !MUT(M_NO_DEFER)))
		os_atomic_set_bool(&dst->update_transform, true);

	if (!MUT(M_SETTINGS_FIRST))
		obs_data_apply(dst->private_settings, src->private_settings);
}

#undef MUT
#undef dstr_printf
#undef obs_data_apply
#undef obs_sceneitem_set_locked
#undef obs_sceneitem_set_crop
#undef obs_data_array_release
#undef obs_hotkey_pair_set_names
#undef obs_hotkey_pair_load
#undef obs_hotkey_pair_save
#undef obs_source_release
#undef obs_sceneitem_set_transition
#undef obs_source_duplicate
#undef obs_source_get_name
#undef obs_sceneitem_set_visibility

typedef void (*copy_fn)(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
			bool duplicate_hotkeys);

static void original_entry(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
			   bool duplicate_hotkeys)
{
	duplicate_item_data(dst, src, defer_texture_update, duplicate_hotkeys);
}

unsigned oracle_scene_duplicate_item_data_probe(copy_fn actual, const struct sdid_script *script);
unsigned oracle_scene_duplicate_item_data_mutants(void);
unsigned oracle_scene_duplicate_item_data_mutant_probe(unsigned index, const struct sdid_script *script);

static void vec(const char *name, const struct vec2 *v)
{
	trace("%s=%08x,%08x;", name, bits(v->x), bits(v->y));
}

static void dump(const struct obs_scene_item *dst)
{
	trace("parent=%d;selected=%d;", scene_index(dst->parent), dst->selected);
	vec("pos", &dst->pos);
	trace("rot=%08x;", bits(dst->rot));
	vec("scale", &dst->scale);
	vec("scale_ref", &dst->scale_ref);
	trace("align=%u;last=%u,%u;", dst->align, dst->last_width, dst->last_height);
	vec("output_scale", &dst->output_scale);
	trace("filter=%d;blend=%d,%d;", (int)dst->scale_filter, (int)dst->blend_method, (int)dst->blend_type);
	trace("box=%llx;", matrix_hash(&dst->box_transform));
	vec("box_scale", &dst->box_scale);
	trace("draw=%llx;", matrix_hash(&dst->draw_transform));
	trace("bounds_type=%d;bounds_align=%u;", (int)dst->bounds_type, dst->bounds_align);
	vec("bounds", &dst->bounds);
	trace("crop_to_bounds=%d;bounds_crop=%d,%d,%d,%d;", dst->crop_to_bounds, dst->bounds_crop.left,
	      dst->bounds_crop.top, dst->bounds_crop.right, dst->bounds_crop.bottom);
	trace("transitions=%d,%d;durations=%u,%u;", source_index(dst->show_transition),
	      source_index(dst->hide_transition), dst->show_transition_duration, dst->hide_transition_duration);
	trace("crop=%d,%d,%d,%d;locked=%d;update=%d;visible=%d;pair=%llu;id=%lld;", dst->crop.left, dst->crop.top,
	      dst->crop.right, dst->crop.bottom, dst->locked, dst->update_transform, dst->user_visible,
	      (unsigned long long)dst->toggle_visibility, (long long)dst->id);
}

/* Bit 1: the trace overflowed. */
static unsigned run(char *out, copy_fn copy, const struct sdid_script *script)
{
	struct sdid_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->script = script;
	w->trace = out;
	out[0] = 0;
	w->next_copy = 2;

	for (int i = 0; i < 2; i++) {
		w->scenes[i].source = &w->scene_sources[i];
		/* The other scene has the other privacy. */
		w->scene_sources[i].context.private = (i == 0) == (script->private_scene != 0);
	}

	struct obs_scene_item *src = &w->src;
	struct obs_scene_item *dst = &w->dst;
	dst->parent = &w->scenes[0];
	dst->id = script->dst_id;
	dst->toggle_visibility = 70;
	dst->user_visible = true;
	dst->private_settings = (obs_data_t *)(void *)&w->settings[0];
	dst->rot = 99.0f;

	src->parent = &w->scenes[1];
	src->id = script->src_id;
	src->toggle_visibility = 30;
	src->user_visible = script->user_visible != 0;
	src->selected = script->selected != 0;
	src->locked = script->locked != 0;
	src->pos.x = script->pos[0];
	src->pos.y = script->pos[1];
	src->rot = script->rot;
	src->scale.x = script->scale[0];
	src->scale.y = script->scale[1];
	src->scale_ref.x = script->pos[1] * 2.0f;
	src->scale_ref.y = script->scale[0] + 3.0f;
	src->align = script->align;
	src->last_width = script->align + 640;
	src->last_height = script->align + 360;
	src->output_scale.x = script->scale[1];
	src->output_scale.y = script->rot;
	src->scale_filter = (enum obs_scale_type)(script->align % 6);
	src->blend_method = (enum obs_blending_method)(script->align % 2);
	src->blend_type = (enum obs_blending_type)(script->align % 7);
	struct vec4 *box_rows[4] = {&src->box_transform.x, &src->box_transform.y, &src->box_transform.z,
				    &src->box_transform.t};
	struct vec4 *draw_rows[4] = {&src->draw_transform.x, &src->draw_transform.y, &src->draw_transform.z,
				     &src->draw_transform.t};
	for (int row = 0; row < 4; row++) {
		for (int col = 0; col < 4; col++) {
			int i = row * 4 + col;
			box_rows[row]->ptr[col] = script->pos[0] + (float)i;
			draw_rows[row]->ptr[col] = script->scale[1] - (float)i;
		}
	}
	src->box_scale.x = script->rot * 0.5f;
	src->box_scale.y = script->pos[0];
	src->bounds_type = (enum obs_bounds_type)(script->align % 7);
	src->bounds_align = script->align ^ 5;
	src->bounds.x = script->scale[0] * 100.0f;
	src->bounds.y = script->scale[1] * 50.0f;
	src->crop_to_bounds = (script->align & 1) != 0;
	src->bounds_crop.left = script->crop[3];
	src->bounds_crop.top = script->crop[2];
	src->bounds_crop.right = script->crop[1];
	src->bounds_crop.bottom = script->crop[0];
	src->crop.left = script->crop[0];
	src->crop.top = script->crop[1];
	src->crop.right = script->crop[2];
	src->crop.bottom = script->crop[3];
	src->show_transition = script->has_show ? &w->transitions[0] : NULL;
	src->hide_transition = script->has_hide ? &w->transitions[1] : NULL;
	src->show_transition_duration = script->show_duration;
	src->hide_transition_duration = script->hide_duration;
	src->private_settings = (obs_data_t *)(void *)&w->settings[1];

	copy(dst, src, script->defer != 0, script->hotkeys != 0);
	dump(dst);

	unsigned result = w->overflow ? 2u : 0u;
	if (w->bad_ref || w->locked || w->held[0] || w->held[1])
		result |= 4;
	current = NULL;
	free(w);
	return result;
}

static unsigned compare(copy_fn expected, copy_fn actual, const struct sdid_script *script)
{
	char *traces = calloc(2, SDID_TRACE_MAX);
	if (!traces)
		abort();
	unsigned result = run(traces, expected, script);
	result |= run(traces + SDID_TRACE_MAX, actual, script);
	if (strcmp(traces, traces + SDID_TRACE_MAX) != 0)
		result |= 1;
	free(traces);
	return result;
}

/* The original against the Rust export. Bit 0: the traces differ; bit 1:
 * a trace overflowed; bit 2: see the top of this file. */
unsigned oracle_scene_duplicate_item_data_probe(copy_fn actual, const struct sdid_script *script)
{
	return compare(original_entry, actual, script);
}

unsigned oracle_scene_duplicate_item_data_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_scene_duplicate_item_data_mutant_probe(unsigned index, const struct sdid_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(original_entry, mutant_entry, script);
	current_mutant = -1;
	return result;
}
