/* The verbatim extracted obs_sceneitem_set_visible() and the real production
 * adapter, over real headers (#5733). Every operation the original makes is a
 * recorder shared by both: the timestamp, the item and child transitions, the
 * group check and enumeration, the active-child insert, the actions mutex,
 * the item_visible signal, the audio check and the immediate visibility (the
 * clock read is not logged; see sv_now). Each event logs its item and the
 * item's user_visible and active_refs at that moment, so order is compared.
 * The two values are the Rust item state's (#7704), so the original's atomics
 * on them are not events: their order shows in those values instead.
 * Each side runs on its own complete native items; the Rust test holds a
 * lock around each probe because the recorders share one current side. */
#include <stdlib.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

enum {
	SV_LOAD = 1,
	SV_STORE,
	SV_TRANSITION,
	SV_IS_GROUP,
	SV_ENUM,
	SV_CHILD_VISIBLE,
	SV_INC,
	SV_DEC,
	SV_ADD,
	SV_LOCK,
	SV_UNLOCK,
	SV_SIGNAL,
	SV_HAS_AUDIO,
	SV_APPLY,
	SV_INVALID,
};
enum { SV_CHILDREN = 3, SV_EVENTS = 64 };

struct sv_event {
	int kind;
	int who; /* 0 the item, 1.. a child, -1 unknown */
	long value;
	bool user_visible;
	long refs;
};

struct sv_side {
	struct obs_scene scene;
	struct obs_source parent_source;
	struct obs_source source;
	struct obs_scene_item item;
	struct obs_scene_item children[SV_CHILDREN];
	unsigned child_count;
	bool audio;
	bool add_fails;
	uint64_t clock;
	unsigned count;
	struct sv_event events[SV_EVENTS];
};

static struct sv_side *sv_side;

static int sv_who(const void *item)
{
	if (item == &sv_side->item)
		return 0;
	for (unsigned i = 0; i < sv_side->child_count; i++) {
		if (item == &sv_side->children[i])
			return (int)i + 1;
	}
	return -1;
}

static void sv_record(int kind, const void *item, long value)
{
	struct sv_side *side = sv_side;
	if (side->count >= SV_EVENTS)
		abort();
	side->events[side->count++] =
		(struct sv_event){kind, sv_who(item), value, side->item.user_visible, side->item.active_refs};
}

/* Which item a field address belongs to, compared as integers so the
 * volatile field pointers need no qualifier-dropping cast. */
static int sv_field_owner(uintptr_t field, size_t offset)
{
	uintptr_t item = field - offset;
	if (item == (uintptr_t)&sv_side->item)
		return 0;
	for (unsigned i = 0; i < sv_side->child_count; i++) {
		if (item == (uintptr_t)&sv_side->children[i])
			return (int)i + 1;
	}
	return -1;
}

/* Not logged: the original reads the clock before its NULL check, the Rust
 * core only for a live item, and the read has no effect. The value is still
 * compared through each queued action's timestamp. */
static uint64_t sv_now(void)
{
	return ++sv_side->clock;
}

static bool sv_load_bool(const volatile bool *field)
{
	if (sv_field_owner((uintptr_t)field, offsetof(struct obs_scene_item, user_visible)) != 0)
		sv_record(SV_INVALID, NULL, 1);
	bool value = *field;
	return value;
}

static bool sv_set_bool(volatile bool *field, bool value)
{
	if (sv_field_owner((uintptr_t)field, offsetof(struct obs_scene_item, user_visible)) != 0)
		sv_record(SV_INVALID, NULL, 2);
	bool old = *field;
	*field = value;
	return old;
}

static long sv_inc_long(volatile long *field)
{
	if (sv_field_owner((uintptr_t)field, offsetof(struct obs_scene_item, active_refs)) != 0)
		sv_record(SV_INVALID, NULL, 3);
	long value = ++*field;
	return value;
}

static long sv_dec_long(volatile long *field)
{
	if (sv_field_owner((uintptr_t)field, offsetof(struct obs_scene_item, active_refs)) != 0)
		sv_record(SV_INVALID, NULL, 4);
	long value = --*field;
	return value;
}

static void sv_transition(obs_sceneitem_t *item, bool visible)
{
	sv_record(SV_TRANSITION, item, visible);
}

static bool sv_is_group(obs_sceneitem_t *item)
{
	bool value = item && item->is_group;
	sv_record(SV_IS_GROUP, item, value);
	return value;
}

static void sv_enum(obs_sceneitem_t *item, bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *), void *param)
{
	sv_record(SV_ENUM, item, param ? *(const bool *)param : -1);
	for (unsigned i = 0; i < sv_side->child_count; i++) {
		if (!callback(&sv_side->scene, &sv_side->children[i], param))
			break;
	}
}

static bool sv_child_visible(const obs_sceneitem_t *item)
{
	bool value = item ? item->user_visible : false;
	sv_record(SV_CHILD_VISIBLE, item, value);
	return value;
}

static bool sv_add(obs_source_t *parent, obs_source_t *child)
{
	if (parent != &sv_side->parent_source || child != &sv_side->source)
		sv_record(SV_INVALID, NULL, 5);
	sv_record(SV_ADD, &sv_side->item, !sv_side->add_fails);
	return !sv_side->add_fails;
}

static int sv_lock(pthread_mutex_t *mutex)
{
	if (mutex != &sv_side->item.actions_mutex)
		sv_record(SV_INVALID, NULL, 6);
	sv_record(SV_LOCK, &sv_side->item, 0);
	return pthread_mutex_lock(mutex);
}

static int sv_unlock(pthread_mutex_t *mutex)
{
	sv_record(SV_UNLOCK, &sv_side->item, 0);
	return pthread_mutex_unlock(mutex);
}

static void sv_apply(struct obs_scene_item *item, bool visible)
{
	sv_record(SV_APPLY, item, visible);
}

/* The two unity-local helpers of obs-scene.c.h, shared by both sides. */
static void signal_parent(obs_scene_t *parent, const char *command, calldata_t *params)
{
	if (parent != &sv_side->scene || strcmp(command, "item_visible") != 0 ||
	    calldata_ptr(params, "item") != &sv_side->item)
		sv_record(SV_INVALID, NULL, 7);
	sv_record(SV_SIGNAL, &sv_side->item, calldata_bool(params, "visible"));
}

static inline bool source_has_audio(obs_source_t *source)
{
	if (source != &sv_side->source)
		sv_record(SV_INVALID, NULL, 8);
	sv_record(SV_HAS_AUDIO, &sv_side->item, sv_side->audio);
	return sv_side->audio;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock sv_lock
#define pthread_mutex_unlock sv_unlock
#define os_gettime_ns sv_now
#define os_atomic_load_bool sv_load_bool
#define os_atomic_set_bool sv_set_bool
#define os_atomic_inc_long sv_inc_long
#define os_atomic_dec_long sv_dec_long
#define obs_sceneitem_do_transition sv_transition
#define obs_sceneitem_is_group sv_is_group
#define obs_sceneitem_group_enum_items sv_enum
#define obs_sceneitem_visible sv_child_visible
#define obs_source_add_active_child sv_add
#define obs_sceneitem_set_visibility sv_apply
#define obs_sceneitem_set_visible oracle_obs_sceneitem_set_visible
bool oracle_obs_sceneitem_set_visible(obs_sceneitem_t *item, bool visible);
#include "scene_item_set_visible.inc"
#undef obs_sceneitem_set_visible
#include "scene_item_set_visible_fields.inc"
#undef obs_sceneitem_set_visibility
#undef obs_source_add_active_child
#undef obs_sceneitem_visible
#undef obs_sceneitem_group_enum_items
#undef obs_sceneitem_is_group
#undef obs_sceneitem_do_transition
#undef os_atomic_dec_long
#undef os_atomic_inc_long
#undef os_atomic_set_bool
#undef os_atomic_load_bool
#undef os_gettime_ns
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static bool sv_init(struct sv_side *side, unsigned flags, long refs, unsigned children)
{
	memset(side, 0xa5, sizeof(*side));
	memset(&side->scene, 0, sizeof(side->scene));
	memset(&side->parent_source, 0, sizeof(side->parent_source));
	memset(&side->source, 0, sizeof(side->source));
	side->scene.source = &side->parent_source;
	side->item.parent = (flags & 2) ? &side->scene : NULL;
	side->item.source = &side->source;
	side->item.user_visible = (flags & 1) != 0;
	side->item.is_group = (flags & 4) != 0;
	side->item.active_refs = refs;
	/* Items a test builds have no Rust state (#7704). */
	side->item.state = NULL;
	memset(&side->item.audio_actions, 0, sizeof(side->item.audio_actions));
	side->audio = (flags & 8) != 0;
	side->add_fails = (flags & 16) != 0;
	side->child_count = (flags & 4) ? (children & 3) : 0;
	for (unsigned i = 0; i < SV_CHILDREN; i++) {
		side->children[i].user_visible = ((children >> (2 + i)) & 1) != 0;
		side->children[i].state = NULL;
	}
	side->clock = 1000;
	side->count = 0;
	return pthread_mutex_init(&side->item.actions_mutex, NULL) == 0;
}

static void sv_free(struct sv_side *side)
{
	da_free(side->item.audio_actions);
	pthread_mutex_destroy(&side->item.actions_mutex);
}

static bool sv_items_equal(const struct sv_side *a, const struct sv_side *b)
{
	struct obs_scene_item x, y;
	memcpy(&x, &a->item, sizeof(x));
	memcpy(&y, &b->item, sizeof(y));
	memset(&x.actions_mutex, 0, sizeof(x.actions_mutex));
	memset(&y.actions_mutex, 0, sizeof(y.actions_mutex));
	x.audio_actions.array = y.audio_actions.array = NULL;
	/* Each side's parent and source are its own structs: compare targets. */
	if ((x.parent == &a->scene) != (y.parent == &b->scene) || x.source != &a->source || y.source != &b->source)
		return false;
	x.parent = y.parent = NULL;
	x.source = y.source = NULL;
	if (memcmp(&x, &y, sizeof(x)))
		return false;
	for (size_t i = 0; i < a->item.audio_actions.num; i++) {
		const struct item_action *p = &a->item.audio_actions.array[i];
		const struct item_action *q = &b->item.audio_actions.array[i];
		if (p->visible != q->visible || p->timestamp != q->timestamp)
			return false;
	}
	for (unsigned i = 0; i < SV_CHILDREN; i++) {
		if (memcmp(&a->children[i], &b->children[i], sizeof(a->children[i])))
			return false;
	}
	return true;
}

static bool sv_events_equal(const struct sv_side *a, const struct sv_side *b)
{
	if (a->count != b->count)
		return false;
	for (unsigned i = 0; i < a->count; i++) {
		const struct sv_event *p = &a->events[i], *q = &b->events[i];
		if (p->kind == SV_INVALID || q->kind == SV_INVALID || p->kind != q->kind || p->who != q->who ||
		    p->value != q->value || p->user_visible != q->user_visible || p->refs != q->refs)
			return false;
	}
	return true;
}

typedef bool (*sv_setter)(obs_sceneitem_t *, bool);
unsigned oracle_scene_item_set_visible_probe(unsigned flags, long refs, unsigned children,
					     const unsigned char *requests, size_t count, sv_setter rust);

/* flags bit 0: start visible; 1: a parent; 2: a group; 3: the source has
 * audio; 4: the active-child insert fails. children bits 0-1: child count
 * (groups only), bits 2-4: each child's visibility. requests: 0 hide, 1 show,
 * 2 hide NULL, 3 show NULL. Returns the 1-based step whose result, event log
 * or items first differ, or 0; 1000 when setup fails. */
unsigned oracle_scene_item_set_visible_probe(unsigned flags, long refs, unsigned children,
					     const unsigned char *requests, size_t count, sv_setter rust)
{
	struct sv_side *expected = malloc(sizeof(*expected));
	struct sv_side *actual = malloc(sizeof(*actual));
	unsigned result = 1000;
	if (!expected || !actual || !sv_init(expected, flags, refs, children))
		goto out_alloc;
	if (!sv_init(actual, flags, refs, children))
		goto out_expected;
	result = 0;
	for (size_t i = 0; i < count && !result; i++) {
		bool visible = (requests[i] & 1) != 0;
		bool null_item = (requests[i] & 2) != 0;
		expected->count = actual->count = 0;
		expected->clock = actual->clock = 1000 + 16 * (uint64_t)i;
		sv_side = expected;
		bool c = oracle_obs_sceneitem_set_visible(null_item ? NULL : &expected->item, visible);
		sv_side = actual;
		bool r = rust(null_item ? NULL : &actual->item, visible);
		sv_side = NULL;
		if (c != r || !sv_events_equal(expected, actual) || !sv_items_equal(expected, actual))
			result = (unsigned)i + 1;
	}
	sv_free(actual);
out_expected:
	sv_free(expected);
out_alloc:
	free(expected);
	free(actual);
	return result;
}
