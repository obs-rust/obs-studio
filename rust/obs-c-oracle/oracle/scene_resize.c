/* Tier 3: the unchanged resize_scene() and resize_group() of
 * libobs/obs-scene-resize.c.h (#7084) as oracle_scene_resize() and
 * oracle_scene_resize_group(), against the Rust exports obs_scene_resize()
 * and obs_scene_resize_group(). Both run on the same real-layout scene,
 * source and items and through the same recording stand-ins for
 * scene_store_size(), size_from_absolute() and update_item_transform(); the
 * export goes through the production adapter
 * (libobs/obs-scene-resize-fields.c.h, compiled here), the original reaches
 * the two static helpers through the same adapter, as in the C reference.
 * The extent fold and obs_scene_transform_val() are the Rust exports for
 * both. The update stand-in recomputes the item's box and draw transforms
 * from its position (relative or absolute), scale, shear and, for the
 * group, its scene's stored size with a centred offset rounded and halved
 * in whole pixels, so every read after it sees what it changed. Each call is
 * logged with its arguments and the item's position (float bits) and resize
 * flag at that moment; after the call the log gets every item's position, resize flag
 * and defer count and the scene's size. Planted mutants of the original run
 * through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define RS_TLS __declspec(thread)
#else
#define RS_TLS _Thread_local
#endif

enum rs_op {
	OP_STORE = 1,
	OP_SIZE_FROM_ABSOLUTE,
	OP_UPDATE,
	OP_ITEM,
	OP_SCENE,
};

#define RS_LOG_MAX 64
#define RS_CHILDREN 4
#define RS_GROUP RS_CHILDREN
#define RS_ITEMS (RS_CHILDREN + 1)
/* One relative unit, in pixels: a power of two keeps the stand-in exact. */
#define RS_UNIT 1024.0f

struct rs_entry {
	unsigned op;
	unsigned item;
	uint32_t a;
	uint32_t b;
	int64_t c;
};

/* The call as the Rust test passes it. */
struct rs_script {
	/* Children in the group's scene, 0 to 4. */
	uint32_t count;
	/* Bit i: child i has relative coordinates; bit 4: the group has. */
	uint32_t relative;
	/* 0: resize_scene() of the group's scene; 1: resize_group(). */
	uint32_t entry;
	int32_t defer;
	int32_t bounds_type;
	bool scene_resize;
	bool centred;
	/* Positions in pixels, scales and shears; the group's last. */
	float pos[RS_ITEMS][2];
	float scale[RS_ITEMS][2];
	float shear[RS_ITEMS];
	/* The group scene's stored size before the call. */
	uint32_t cx;
	uint32_t cy;
};

struct rs_log {
	unsigned count;
	struct rs_entry entries[RS_LOG_MAX];
};

struct rs_run {
	struct rs_log *log;
	const struct rs_script *script;
	struct obs_scene *scene;
	struct obs_scene_item *items;
};

static RS_TLS struct rs_run *current_run;

static uint32_t bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return u;
}

static unsigned which(const void *ptr)
{
	struct rs_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->scene)
		return 50;
	for (unsigned i = 0; i < RS_ITEMS; i++) {
		if (ptr == &run->items[i])
			return 10 + i;
	}
	return 99;
}

static void record(unsigned op, const void *item, uint32_t a, uint32_t b, int64_t c)
{
	struct rs_log *log = current_run->log;
	if (log->count < RS_LOG_MAX) {
		struct rs_entry *e = &log->entries[log->count];
		memset(e, 0, sizeof(*e));
		e->op = op;
		e->item = which(item);
		e->a = a;
		e->b = b;
		e->c = c;
	}
	log->count++;
}

static void set_row(struct vec4 *row, float x, float y, float z, float w)
{
	row->x = x;
	row->y = y;
	row->z = z;
	row->w = w;
}

/* The item's transforms from its fields: scale and shear, then its position
 * in pixels less a centred group's offset; the box spans the item's size. */
static void compute_transforms(struct obs_scene_item *item)
{
	struct rs_run *run = current_run;
	bool is_group = item == &run->items[RS_GROUP];
	float unit = item->absolute_coordinates ? 1.0f : RS_UNIT;
	float w = is_group ? (float)run->scene->cx : 10.0f + 7.0f * (float)(item - run->items);
	float h = is_group ? (float)run->scene->cy : 5.0f + 3.0f * (float)(item - run->items);
	float off_x = 0.0f;
	float off_y = 0.0f;
	if (is_group && run->script->centred) {
		off_x = (float)((int)ceilf(w * item->scale.x) / 2);
		off_y = (float)((int)ceilf(h * item->scale.y) / 2);
	}
	float tx = item->pos.x * unit - off_x;
	float ty = item->pos.y * unit - off_y;
	float shear = run->script->shear[item - run->items];

	set_row(&item->draw_transform.x, item->scale.x, shear, 0.0f, 0.0f);
	set_row(&item->draw_transform.y, -shear, item->scale.y, 0.0f, 0.0f);
	set_row(&item->draw_transform.z, 0.0f, 0.0f, 1.0f, 0.0f);
	set_row(&item->draw_transform.t, tx, ty, 0.0f, 1.0f);
	set_row(&item->box_transform.x, item->scale.x * w, shear * w, 0.0f, 0.0f);
	set_row(&item->box_transform.y, -shear * h, item->scale.y * h, 0.0f, 0.0f);
	set_row(&item->box_transform.z, 0.0f, 0.0f, 1.0f, 0.0f);
	set_row(&item->box_transform.t, tx, ty, 0.0f, 1.0f);
}

static inline void rec_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy)
{
	record(OP_STORE, scene, cx, cy, 0);
	scene->cx = (long)cx;
	scene->cy = (long)cy;
}

static inline void rec_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_SIZE_FROM_ABSOLUTE, item, bits(v->x), bits(v->y), 0);
	dst->x = v->x / RS_UNIT;
	dst->y = v->y / RS_UNIT;
}

static void rec_update(struct obs_scene_item *item, bool update_tex)
{
	/* With the resize flag, so its clear is ordered against the update. */
	record(OP_UPDATE, item, bits(item->pos.x), bits(item->pos.y),
	       (int64_t)update_tex + 10 * item->update_group_resize);
	compute_transforms(item);
}

#define scene_store_size rec_store_size
#define size_from_absolute rec_size_from_absolute
#define update_item_transform rec_update
#define resize_scene fields_resize_scene
#define resize_group fields_resize_group

/* The production adapter the Rust exports call; the helpers are static in
 * obs-scene.c.h, so it reaches the stand-ins here. */
#include "libobs/obs-scene-resize-fields.c.h"
#undef resize_group
#undef resize_scene
#undef size_from_absolute
#undef scene_store_size

/* The original, which reaches the two static helpers through the adapter,
 * as in the C reference, and calls update_item_transform() itself. */
#include "libobs/obs-scene-resize.c.h"

void oracle_scene_resize(obs_scene_t *scene);
void oracle_scene_resize_group(obs_sceneitem_t *group, bool scene_resize);

void oracle_scene_resize(obs_scene_t *scene)
{
	resize_scene(scene);
}

void oracle_scene_resize_group(obs_sceneitem_t *group, bool scene_resize)
{
	resize_group(group, scene_resize);
}

typedef void (*scene_fn)(obs_scene_t *scene);
typedef void (*group_fn)(obs_sceneitem_t *group, bool scene_resize);

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool empty_no_store;
	bool empty_goes_on;
	bool skip_shift;
	bool never_convert;
	bool always_convert;
	bool skip_child_update;
	bool store_before_shift;
	bool defer_at_zero;
	bool ignore_bounds;
	bool ignore_scene_resize;
	bool no_update_between;
	bool delta_not_converted;
	bool clear_after_update;
	bool skip_final_update;
	bool target_from_max;
	bool subtract_delta;
};

static RS_TLS const struct mutant_shape *current_shape;

static bool mutant_base(const struct mutant_shape *m, obs_scene_t *scene, struct vec2 *minv, struct vec2 *maxv,
			struct vec2 *scale)
{
	obs_scene_extent_init(minv, maxv);

	obs_sceneitem_t *item = scene->first_item;
	if (!item) {
		if (!m->empty_no_store)
			obs_scene_resize_store_size(scene, 0, 0);
		if (!m->empty_goes_on)
			return false;
	}

	while (item) {
		obs_scene_extent_add(minv, maxv, &item->box_transform);
		item = item->next;
	}

	uint32_t cx;
	uint32_t cy;
	if (m->store_before_shift) {
		obs_scene_extent_size(scale, &cx, &cy, minv, maxv);
		obs_scene_resize_store_size(scene, cx, cy);
	}

	item = scene->first_item;
	if (item) {
		struct vec2 minv_rel;
		bool convert = !item->absolute_coordinates;
		if (m->never_convert)
			convert = false;
		if (m->always_convert)
			convert = true;
		if (convert)
			obs_scene_resize_size_from_absolute(&minv_rel, minv, item);
		else
			vec2_copy(&minv_rel, minv);

		while (item) {
			if (!m->skip_shift)
				vec2_sub(&item->pos, &item->pos, &minv_rel);
			if (!m->skip_child_update)
				rec_update(item, false);
			item = item->next;
		}
	}

	if (!m->store_before_shift) {
		obs_scene_extent_size(scale, &cx, &cy, minv, maxv);
		obs_scene_resize_store_size(scene, cx, cy);
	}
	return true;
}

static void mutant_scene(obs_scene_t *scene)
{
	struct vec2 minv, maxv, scale;
	mutant_base(current_shape, scene, &minv, &maxv, &scale);
}

static void mutant_group(obs_sceneitem_t *group, bool scene_resize)
{
	const struct mutant_shape *m = current_shape;
	obs_scene_t *scene = group->source->context.data;
	struct vec2 minv, maxv, scale;

	long defer = os_atomic_load_long(&group->defer_group_resize);
	if (m->defer_at_zero ? defer >= 0 : defer > 0)
		return;

	if (!mutant_base(m, scene, &minv, &maxv, &scale))
		return;

	bool no_bounds = group->bounds_type == OBS_BOUNDS_NONE || m->ignore_bounds;
	if (no_bounds && (!scene_resize || m->ignore_scene_resize)) {
		struct vec2 target, now, delta;

		vec2_copy(&target, m->target_from_max ? &maxv : &minv);
		obs_scene_transform_val(&target, &group->draw_transform);

		if (!m->no_update_between)
			rec_update(group, false);

		vec2_zero(&now);
		obs_scene_transform_val(&now, &group->draw_transform);

		vec2_sub(&delta, &target, &now);
		if (!group->absolute_coordinates && !m->delta_not_converted)
			obs_scene_resize_size_from_absolute(&delta, &delta, group);
		if (m->subtract_delta)
			vec2_sub(&group->pos, &group->pos, &delta);
		else
			vec2_add(&group->pos, &group->pos, &delta);
	}

	if (!m->clear_after_update)
		os_atomic_set_bool(&group->update_group_resize, false);

	if (!m->skip_final_update)
		rec_update(group, false);

	if (m->clear_after_update)
		os_atomic_set_bool(&group->update_group_resize, false);
}

#undef update_item_transform

#define RS_MUTANTS 16

static const struct mutant_shape shapes[RS_MUTANTS] = {
	{.empty_no_store = true},      {.empty_goes_on = true},     {.skip_shift = true},
	{.never_convert = true},       {.always_convert = true},    {.skip_child_update = true},
	{.store_before_shift = true},  {.defer_at_zero = true},     {.ignore_bounds = true},
	{.ignore_scene_resize = true}, {.no_update_between = true}, {.delta_not_converted = true},
	{.clear_after_update = true},  {.skip_final_update = true}, {.target_from_max = true},
	{.subtract_delta = true},
};

unsigned oracle_scene_resize_probe(scene_fn scene_actual, group_fn group_actual, const struct rs_script *script);
unsigned oracle_scene_resize_mutants(void);
unsigned oracle_scene_resize_mutant_probe(unsigned index, const struct rs_script *script);

static void run(struct rs_log *log, scene_fn scene_entry, group_fn group_entry, const struct rs_script *s)
{
	/* Large, so on the heap; each run has its own (tests run in parallel). */
	struct obs_scene *scene = calloc(1, sizeof(*scene));
	struct obs_source *source = calloc(1, sizeof(*source));
	struct obs_scene_item *items = calloc(RS_ITEMS, sizeof(*items));
	if (!scene || !source || !items)
		abort();
	source->context.data = scene;
	scene->source = source;
	scene->cx = (long)s->cx;
	scene->cy = (long)s->cy;

	struct rs_run state = {.log = log, .script = s, .scene = scene, .items = items};
	current_run = &state;

	unsigned count = s->count > RS_CHILDREN ? RS_CHILDREN : s->count;
	for (unsigned i = 0; i < RS_ITEMS; i++) {
		struct obs_scene_item *item = &items[i];
		item->absolute_coordinates = !((s->relative >> i) & 1);
		float unit = item->absolute_coordinates ? 1.0f : RS_UNIT;
		item->pos.x = s->pos[i][0] / unit;
		item->pos.y = s->pos[i][1] / unit;
		item->scale.x = s->scale[i][0];
		item->scale.y = s->scale[i][1];
	}
	for (unsigned i = 0; i < count; i++) {
		items[i].parent = scene;
		items[i].next = i + 1 < count ? &items[i + 1] : NULL;
		items[i].prev = i ? &items[i - 1] : NULL;
	}
	scene->first_item = count ? &items[0] : NULL;

	struct obs_scene_item *group = &items[RS_GROUP];
	group->is_group = true;
	group->source = source;
	group->bounds_type = (enum obs_bounds_type)s->bounds_type;
	group->defer_group_resize = s->defer;
	group->update_group_resize = true;
	for (unsigned i = 0; i < RS_ITEMS; i++)
		compute_transforms(&items[i]);

	if (s->entry)
		group_entry(group, s->scene_resize);
	else
		scene_entry(scene);

	for (unsigned i = 0; i < RS_ITEMS; i++)
		record(OP_ITEM, &items[i], bits(items[i].pos.x), bits(items[i].pos.y),
		       (int64_t)items[i].update_group_resize * 1000 + items[i].defer_group_resize);
	record(OP_SCENE, scene, (uint32_t)scene->cx, (uint32_t)scene->cy, 0);

	current_run = NULL;
	free(items);
	free(source);
	free(scene);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct rs_log *x, const struct rs_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < RS_LOG_MAX ? x->count : RS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct rs_entry *a = &x->entries[i];
		const struct rs_entry *b = &y->entries[i];
		if (a->op != b->op || a->item != b->item || a->a != b->a || a->b != b->b || a->c != b->c)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(scene_fn scene_expected, group_fn group_expected, scene_fn scene_actual, group_fn group_actual,
			const struct rs_script *s)
{
	struct rs_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], scene_expected, group_expected, s);
	run(&logs[1], scene_actual, group_actual, s);
	unsigned result = 0;
	if (logs[0].count > RS_LOG_MAX || logs[1].count > RS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust exports. */
unsigned oracle_scene_resize_probe(scene_fn scene_actual, group_fn group_actual, const struct rs_script *script)
{
	return compare(oracle_scene_resize, oracle_scene_resize_group, scene_actual, group_actual, script);
}

unsigned oracle_scene_resize_mutants(void)
{
	return RS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_resize_mutant_probe(unsigned index, const struct rs_script *script)
{
	if (index >= RS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_scene_resize, oracle_scene_resize_group, mutant_scene, mutant_group, script);
	current_shape = NULL;
	return result;
}
