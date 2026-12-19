/* Tier 3: the unchanged get_ungrouped_transform(), remove_group_transform()
 * and apply_group_transform() of
 * libobs/obs-scenes-group-item-transform.c.h (#7234) against the Rust
 * exports obs_scene_group_item_ungrouped_run(),
 * obs_scene_group_item_remove_run() and obs_scene_group_item_apply_run().
 * Both run on the same real-layout item, group and parent scene and through
 * the same recording stand-ins for the four coordinate conversions of
 * obs-scene.c.h, matrix4_inv(), obs_scene_group_transform() and
 * update_item_transform(), each with its own deterministic math so a swapped
 * or skipped step shows; the fold stand-in can flip the item's
 * absolute_coordinates, so the second read of the flag is observed. The
 * exports go through the production adapter
 * (libobs/obs-scenes-group-item-transform-fields.c.h, compiled here). The
 * call logs and the item's (or the out-parameters') final values are
 * compared field by field, as bit patterns. Planted mutants of the
 * originals run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SGIT_TLS __declspec(thread)
#else
#define SGIT_TLS _Thread_local
#endif

#define SGIT_LOG_MAX 32

enum sgit_op {
	OP_SIZE_TO = 1,
	OP_POS_TO,
	OP_SIZE_FROM,
	OP_POS_FROM,
	OP_INVERT,
	OP_FOLD,
	OP_FOLD_VALUES,
	OP_UPDATE,
	OP_RESULT_POS,
	OP_RESULT_SCALE_ROT,
};

enum sgit_entry {
	ENTRY_UNGROUPED,
	ENTRY_REMOVE,
	ENTRY_APPLY,
};

/* `struct Script` of scene_group_item_transform_parity.rs. */
struct sgit_script {
	float pos[2];
	float scale[2];
	float rot;
	float group_rot;
	float draw[16];
	uint8_t entry;
	uint8_t absolute;
	uint8_t has_parent;
	uint8_t null_group;
	/* The fold stand-in flips the item's absolute_coordinates. */
	uint8_t flip;
	uint8_t pad[3];
};

struct sgit_entry_log {
	int op;
	long long who;
	uint32_t v[4];
};

struct sgit_log {
	unsigned count;
	struct sgit_entry_log entries[SGIT_LOG_MAX];
};

struct sgit_world {
	struct obs_scene parent;
	struct obs_scene_item item;
	struct obs_scene_item group;
	const struct sgit_script *script;
	struct sgit_log *log;
};

static SGIT_TLS struct sgit_world *current;

static uint32_t bits(float f)
{
	uint32_t u;
	memcpy(&u, &f, sizeof(u));
	return u;
}

static long long who(const void *p)
{
	if (p == &current->item)
		return 0;
	if (p == &current->group)
		return 1;
	return p ? -2 : -1;
}

static void record(int op, long long w, float a, float b, float c, float d)
{
	struct sgit_log *log = current->log;
	if (log->count < SGIT_LOG_MAX) {
		struct sgit_entry_log *e = &log->entries[log->count];
		e->op = op;
		e->who = w;
		e->v[0] = bits(a);
		e->v[1] = bits(b);
		e->v[2] = bits(c);
		e->v[3] = bits(d);
	}
	log->count++;
}

/* FNV-1a over a matrix's bit patterns. */
static long long matrix_hash(const struct matrix4 *m)
{
	const float *f = m->x.ptr;
	uint64_t h = 1469598103934665603ull;
	for (int i = 0; i < 16; i++) {
		h ^= bits(f[i]);
		h *= 1099511628211ull;
	}
	return (long long)(h >> 1);
}

/* The conversions of obs-scene.c.h that the original and the adapter call. */
static inline void size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_SIZE_TO, who(item), v->x, v->y, 0.0f, 0.0f);
	const float x = v->x * 3.0f + 1.0f;
	const float y = v->y * 5.0f - 2.0f;
	vec2_set(dst, x, y);
}

static inline void pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_POS_TO, who(item), v->x, v->y, 0.0f, 0.0f);
	const float x = v->x * 7.0f + 3.0f;
	const float y = v->y * 2.0f + 11.0f;
	vec2_set(dst, x, y);
}

static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_SIZE_FROM, who(item), v->x, v->y, 0.0f, 0.0f);
	const float x = v->x * 0.25f - 1.0f;
	const float y = v->y * 0.5f + 6.0f;
	vec2_set(dst, x, y);
}

static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	record(OP_POS_FROM, who(item), v->x, v->y, 0.0f, 0.0f);
	const float x = v->x - 13.0f;
	const float y = v->y * 9.0f + 0.25f;
	vec2_set(dst, x, y);
}

static bool rec_matrix4_inv(struct matrix4 *dst, const struct matrix4 *m)
{
	record(OP_INVERT, matrix_hash(m), 0.0f, 0.0f, 0.0f, 0.0f);
	const float *in = m->x.ptr;
	float *out = dst->x.ptr;
	for (int i = 0; i < 16; i++)
		out[i] = -in[i] + (float)i * 0.5f;
	return true;
}

static void rec_group_transform(const struct matrix4 *m, struct vec2 *pos, struct vec2 *scale, float *rot,
				float rot_delta)
{
	record(OP_FOLD, matrix_hash(m), *rot, rot_delta, 0.0f, 0.0f);
	record(OP_FOLD_VALUES, 0, pos->x, pos->y, scale->x, scale->y);
	pos->x += m->t.x;
	pos->y += m->t.y;
	scale->x *= m->x.x;
	scale->y *= m->y.y;
	*rot += rot_delta;
	if (current->script->flip)
		current->item.absolute_coordinates = !current->item.absolute_coordinates;
}

static void rec_update_item_transform(struct obs_scene_item *item, bool update_tex)
{
	record(OP_UPDATE, who(item), update_tex ? 1.0f : 0.0f, 0.0f, 0.0f, 0.0f);
}

#define matrix4_inv rec_matrix4_inv
#define obs_scene_group_transform rec_group_transform
#define update_item_transform rec_update_item_transform

/* The adapter; its own static wrappers are renamed so the originals keep
 * their names. */
#define get_ungrouped_transform fields_get_ungrouped_transform
#define remove_group_transform fields_remove_group_transform
#define apply_group_transform fields_apply_group_transform
#include "libobs/obs-scenes-group-item-transform-fields.c.h"
#undef get_ungrouped_transform
#undef remove_group_transform
#undef apply_group_transform

/* The originals. */
#include "libobs/obs-scenes-group-item-transform.c.h"

/* Planted mutants of the originals, each one change. */
enum mutant {
	M_NO_PARENT_CHECK,
	M_NO_TO_ABSOLUTE,
	M_APPLY_ROT_SIGN,
	M_APPLY_NO_INVERT,
	M_POS_BEFORE_SIZE,
	M_ONE_FLAG_READ,
	M_NO_UPDATE,
	M_UPDATE_TEX,
	M_REMOVE_KEEPS_ROT,
	M_UNGROUPED_INVERTS,
	M_COUNT,
};

static SGIT_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_fold(obs_sceneitem_t *item, const struct matrix4 *m, struct vec2 *pos, struct vec2 *scale,
			float *rot, float rot_delta)
{
	struct vec2 scale_abs;
	struct vec2 pos_abs;
	bool absolute = item->absolute_coordinates;

	if (absolute || MUT(M_NO_TO_ABSOLUTE)) {
		vec2_copy(&scale_abs, scale);
		vec2_copy(&pos_abs, pos);
	} else if (MUT(M_POS_BEFORE_SIZE)) {
		pos_to_absolute(&pos_abs, pos, item);
		size_to_absolute(&scale_abs, scale, item);
	} else {
		size_to_absolute(&scale_abs, scale, item);
		pos_to_absolute(&pos_abs, pos, item);
	}

	obs_scene_group_transform(m, &pos_abs, &scale_abs, rot, rot_delta);

	if (MUT(M_ONE_FLAG_READ) ? absolute : item->absolute_coordinates) {
		vec2_copy(scale, &scale_abs);
		vec2_copy(pos, &pos_abs);
	} else {
		size_from_absolute(scale, &scale_abs, item);
		pos_from_absolute(pos, &pos_abs, item);
	}
}

static void mutant_ungrouped(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale,
			     float *rot)
{
	struct matrix4 transform;
	if (MUT(M_UNGROUPED_INVERTS))
		matrix4_inv(&transform, &group->draw_transform);
	else
		matrix4_copy(&transform, &group->draw_transform);
	mutant_fold(item, &transform, pos, scale, rot, group->rot);
}

static void mutant_remove(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	obs_scene_t *parent = item->parent;
	if ((!parent && !MUT(M_NO_PARENT_CHECK)) || !group)
		return;

	float rot = item->rot;
	mutant_ungrouped(group, item, &item->pos, &item->scale, &rot);
	if (!MUT(M_REMOVE_KEEPS_ROT))
		item->rot = rot;

	if (!MUT(M_NO_UPDATE))
		update_item_transform(item, MUT(M_UPDATE_TEX));
}

static void mutant_apply(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	struct matrix4 transform;
	if (MUT(M_APPLY_NO_INVERT))
		matrix4_copy(&transform, &group->draw_transform);
	else
		matrix4_inv(&transform, &group->draw_transform);

	float rot = item->rot;
	mutant_fold(item, &transform, &item->pos, &item->scale, &rot, MUT(M_APPLY_ROT_SIGN) ? group->rot : -group->rot);
	item->rot = rot;

	if (!MUT(M_NO_UPDATE))
		update_item_transform(item, MUT(M_UPDATE_TEX));
}

#undef MUT
#undef matrix4_inv
#undef obs_scene_group_transform
#undef update_item_transform

typedef void (*ungrouped_fn)(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale,
			     float *rot);
typedef void (*remove_fn)(obs_sceneitem_t *group, obs_sceneitem_t *item);
typedef void (*apply_fn)(obs_sceneitem_t *item, obs_sceneitem_t *group);

struct sgit_entries {
	ungrouped_fn ungrouped;
	remove_fn remove;
	apply_fn apply;
};

unsigned oracle_scene_group_item_transform_probe(ungrouped_fn ungrouped, remove_fn remove, apply_fn apply,
						 const struct sgit_script *script);
unsigned oracle_scene_group_item_transform_mutants(void);
unsigned oracle_scene_group_item_transform_mutant_probe(unsigned index, const struct sgit_script *script);

static void run(struct sgit_log *log, const struct sgit_entries *entries, const struct sgit_script *script)
{
	struct sgit_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	w->log = log;
	w->script = script;
	w->item.pos.x = script->pos[0];
	w->item.pos.y = script->pos[1];
	w->item.scale.x = script->scale[0];
	w->item.scale.y = script->scale[1];
	w->item.rot = script->rot;
	w->item.absolute_coordinates = script->absolute != 0;
	w->item.parent = script->has_parent ? &w->parent : NULL;
	w->group.rot = script->group_rot;
	w->group.is_group = true;
	memcpy(w->group.draw_transform.x.ptr, script->draw, sizeof(script->draw));
	w->group.parent = &w->parent;
	current = w;

	obs_sceneitem_t *group = script->null_group ? NULL : &w->group;
	switch (script->entry) {
	case ENTRY_UNGROUPED: {
		/* Values apart from the item's own, so the entry must use these. */
		struct vec2 pos, scale;
		vec2_set(&pos, script->pos[0] + 0.5f, script->pos[1] - 0.25f);
		vec2_set(&scale, script->scale[0] * 2.0f, script->scale[1] + 1.0f);
		float rot = script->rot - 3.0f;
		entries->ungrouped(&w->group, &w->item, &pos, &scale, &rot);
		record(OP_RESULT_POS, 2, pos.x, pos.y, 0.0f, 0.0f);
		record(OP_RESULT_SCALE_ROT, 2, scale.x, scale.y, rot, 0.0f);
		break;
	}
	case ENTRY_REMOVE:
		entries->remove(group, &w->item);
		break;
	default:
		entries->apply(&w->item, &w->group);
		break;
	}
	record(OP_RESULT_POS, 0, w->item.pos.x, w->item.pos.y, w->item.absolute_coordinates ? 1.0f : 0.0f, 0.0f);
	record(OP_RESULT_SCALE_ROT, 0, w->item.scale.x, w->item.scale.y, w->item.rot, 0.0f);
	record(OP_RESULT_SCALE_ROT, 1, w->group.rot, w->group.draw_transform.t.x, w->group.draw_transform.t.y, 0.0f);
	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sgit_log *x, const struct sgit_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SGIT_LOG_MAX ? x->count : SGIT_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sgit_entry_log *a = &x->entries[i];
		const struct sgit_entry_log *b = &y->entries[i];
		if (a->op != b->op || a->who != b->who)
			return false;
		for (int k = 0; k < 4; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(const struct sgit_entries *expected, const struct sgit_entries *actual,
			const struct sgit_script *script)
{
	struct sgit_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();

	run(&logs[0], expected, script);
	run(&logs[1], actual, script);

	unsigned result = 0;
	if (logs[0].count > SGIT_LOG_MAX || logs[1].count > SGIT_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

static const struct sgit_entries originals = {get_ungrouped_transform, remove_group_transform, apply_group_transform};
static const struct sgit_entries mutants = {mutant_ungrouped, mutant_remove, mutant_apply};

/* The originals against the Rust exports. */
unsigned oracle_scene_group_item_transform_probe(ungrouped_fn ungrouped, remove_fn remove, apply_fn apply,
						 const struct sgit_script *script)
{
	const struct sgit_entries actual = {ungrouped, remove, apply};
	return compare(&originals, &actual, script);
}

unsigned oracle_scene_group_item_transform_mutants(void)
{
	return M_COUNT;
}

/* The originals against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_group_item_transform_mutant_probe(unsigned index, const struct sgit_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(&originals, &mutants, script);
	current_mutant = -1;
	return result;
}
