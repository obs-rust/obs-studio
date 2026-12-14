/* The verbatim extracted obs_sceneitem_force_update_transform() and the real
 * production adapter, over real headers. The scene's update_item_transform()
 * is a recording stand-in shared by both: each call logs the flag, defer
 * count and update_tex it saw, and may mark the item dirty again (as a signal
 * handler can). It has its own name because the precompiled header declares
 * the real update_item_transform() since obs-scene.c.h moved it out
 * (obs-scene-item-transform-update.c.h); the macro below renames this file's
 * own uses, the definition and the extracted call. Items are complete native
 * structs inside a per-probe owner, so parallel probes share no state. */
#include <stdlib.h>
#include <string.h>
#define obs_sceneitem_force_update_transform oracle_obs_sceneitem_force_update_transform
#include "libobs/build/libobs.pch.h"
#define update_item_transform oracle_force_update_item_transform

/* The recording stand-in, declared before the extracted adapter calls it;
 * the macro above gives it its own name. */
static void update_item_transform(struct obs_scene_item *item, bool update_tex);
#include "scene-item-force-update-transform.inc"
#undef obs_sceneitem_force_update_transform
#include "scene_item_force_update_transform_fields.inc"

enum { FORCE_EVENTS = 4 };
struct force_event {
	bool flag;
	long defer;
	bool update_tex;
};
struct force_item {
	struct obs_scene_item item;
	bool redirty;
	unsigned count;
	struct force_event events[FORCE_EVENTS];
};

static void update_item_transform(struct obs_scene_item *item, bool update_tex)
{
	struct force_item *owner = (struct force_item *)(uintptr_t)((char *)item - offsetof(struct force_item, item));
	if (owner->count >= FORCE_EVENTS)
		abort();
	struct force_event *event = &owner->events[owner->count++];
	event->flag = os_atomic_load_bool(&item->update_transform);
	event->defer = os_atomic_load_long(&item->defer_update);
	event->update_tex = update_tex;
	if (owner->redirty)
		os_atomic_set_bool(&item->update_transform, true);
}

typedef void (*force_operation)(obs_sceneitem_t *);
unsigned oracle_scene_item_force_update_probe(long defer, unsigned flags, const unsigned char *ops, size_t count,
					      force_operation rust);

static bool force_events_equal(const struct force_item *a, const struct force_item *b)
{
	if (a->count != b->count)
		return false;
	for (unsigned i = 0; i < a->count; i++) {
		if (a->events[i].flag != b->events[i].flag || a->events[i].defer != b->events[i].defer ||
		    a->events[i].update_tex != b->events[i].update_tex)
			return false;
	}
	return true;
}

/* flags bit 0: start dirty; bit 1: the rebuild marks the item dirty again;
 * bit 2: a parent pointer (never dereferenced here). ops: 0 forces the item,
 * 1 marks it dirty, 2 forces NULL, 3 toggles redirty. Returns the 1-based
 * step whose whole item or call log first differs, or 0. */
unsigned oracle_scene_item_force_update_probe(long defer, unsigned flags, const unsigned char *ops, size_t count,
					      force_operation rust)
{
	struct obs_scene scene;
	struct force_item expected, actual;
	memset(&expected, 0xa5, sizeof(expected));
	expected.item.parent = (flags & 4) ? &scene : NULL;
	os_atomic_store_long(&expected.item.defer_update, defer);
	os_atomic_store_bool(&expected.item.update_transform, (flags & 1) != 0);
	expected.redirty = (flags & 2) != 0;
	memcpy(&actual, &expected, sizeof(actual));
	for (size_t i = 0; i < count; i++) {
		expected.count = actual.count = 0;
		switch (ops[i]) {
		case 0:
			oracle_obs_sceneitem_force_update_transform(&expected.item);
			rust(&actual.item);
			break;
		case 1:
			os_atomic_set_bool(&expected.item.update_transform, true);
			os_atomic_set_bool(&actual.item.update_transform, true);
			break;
		case 2:
			oracle_obs_sceneitem_force_update_transform(NULL);
			rust(NULL);
			break;
		default:
			expected.redirty = !expected.redirty;
			actual.redirty = !actual.redirty;
			break;
		}
		if (memcmp(&expected.item, &actual.item, sizeof(expected.item)) || expected.redirty != actual.redirty ||
		    !force_events_equal(&expected, &actual))
			return (unsigned)i + 1;
	}
	return 0;
}
