/* Original migration body, real private layouts, and traced dependency seams. */
#include "libobs/build/libobs.pch.h"
#include <string.h>

void oracle_obs_canvas_move_scene(obs_scene_t *scene, obs_canvas_t *dst);
/* The traced membership changes below: obs_canvas_remove_source() and
 * obs_canvas_insert_source() themselves are Rust exports of obs-core (#6604),
 * which the Rust side reaches through the adapters of canvas_move_fields. */
static void canvas_move_remove_source(obs_source_t *source);
static void canvas_move_insert_source(obs_canvas_t *canvas, obs_source_t *source);
/* The reference each group keeps while it moves (#8021), traced too. */
static obs_source_t *canvas_move_get_ref(obs_source_t *source);
static void canvas_move_release(obs_source_t *source);
#define obs_canvas_remove_source canvas_move_remove_source
#define obs_canvas_insert_source canvas_move_insert_source
#define obs_source_get_ref canvas_move_get_ref
#define obs_source_release canvas_move_release
#define obs_canvas_move_scene oracle_obs_canvas_move_scene
#include "libobs/obs-canvas-move.c.h"
#undef obs_canvas_move_scene
#include "canvas_move_fields.inc"
#undef obs_source_release
#undef obs_source_get_ref
#undef obs_canvas_insert_source
#undef obs_canvas_remove_source
#include "scene_enum_items.h"

enum { CANVAS_MOVE_ITEMS = 8, CANVAS_MOVE_SOURCES = CANVAS_MOVE_ITEMS + 2 };
struct canvas_move_fixture {
	struct obs_canvas canvases[2];
	struct obs_weak_canvas weak[2];
	struct obs_source sources[CANVAS_MOVE_SOURCES];
	struct obs_scene scene;
	struct obs_scene_item items[CANVAS_MOVE_ITEMS];
	bool present[CANVAS_MOVE_ITEMS];
	bool observer[CANVAS_MOVE_ITEMS];
	/* The enumeration's snapshot, and the items it asked the removed flag of. */
	bool snapshot[CANVAS_MOVE_ITEMS];
	bool checked[CANVAS_MOVE_ITEMS];
	unsigned events[128];
	unsigned count;
	unsigned length;
	bool valid;
};
#if defined(_MSC_VER)
static __declspec(thread) struct canvas_move_fixture *canvas_move_current;
#else
static _Thread_local struct canvas_move_fixture *canvas_move_current;
#endif

static void canvas_move_event(unsigned operation, obs_source_t *source, unsigned canvas)
{
	struct canvas_move_fixture *f = canvas_move_current;
	if (f->count >= 128) {
		f->valid = false;
		return;
	}
	unsigned index = source ? (unsigned)(source - f->sources) : 0;
	f->events[f->count++] = operation * 256 + index * 2 + canvas;
}

static void canvas_move_remove_source(obs_source_t *source)
{
	struct canvas_move_fixture *f = canvas_move_current;
	if (!source || !source->canvas) {
		f->valid = false;
		return;
	}
	struct obs_weak_canvas *old = source->canvas;
	unsigned canvas = (unsigned)(old - f->weak);
	canvas_move_event(1, source, canvas);
	source->canvas = NULL;
	if (strcmp(source->info.id, "group") == 0) {
		for (unsigned i = 0; i < f->length; ++i) {
			if (f->items[i].source != source)
				continue;
			f->observer[i] = false;
			if (f->scene.source->canvas == old)
				f->present[i] = false;
		}
	}
}

static void canvas_move_insert_source(obs_canvas_t *canvas, obs_source_t *source)
{
	struct canvas_move_fixture *f = canvas_move_current;
	unsigned index = (unsigned)(canvas - f->canvases);
	if (source->canvas || index > 1)
		f->valid = false;
	source->canvas = &f->weak[index];
	canvas_move_event(2, source, index);
}

static obs_source_t *canvas_move_get_ref(obs_source_t *source)
{
	struct canvas_move_fixture *f = canvas_move_current;
	if (!source)
		f->valid = false;
	canvas_move_event(4, source, 0);
	return source;
}

static void canvas_move_release(obs_source_t *source)
{
	canvas_move_event(5, source, 0);
}

/* The scene enumeration's steps (oracle/scene_enum_items.h), for both
 * sides: the scene's list is the items still present, in order. The lock
 * checks the scene and records the enumeration; a walk that stopped before
 * an item still present at the end (the callback returned false) is
 * invalid. References are not counted here. */
static unsigned canvas_move_item_index(obs_sceneitem_t *item)
{
	return (unsigned)(item - canvas_move_current->items);
}

static obs_sceneitem_t *canvas_move_present_from(unsigned index)
{
	struct canvas_move_fixture *f = canvas_move_current;
	for (unsigned i = index; i < f->length; ++i) {
		if (f->present[i])
			return &f->items[i];
	}
	return NULL;
}

static void canvas_move_enum_lock(obs_scene_t *scene)
{
	struct canvas_move_fixture *f = canvas_move_current;
	f->valid = f->valid && scene == &f->scene;
	canvas_move_event(3, NULL, 0);
	memset(f->snapshot, 0, sizeof(f->snapshot));
	memset(f->checked, 0, sizeof(f->checked));
}

static void canvas_move_enum_unlock(obs_scene_t *scene)
{
	struct canvas_move_fixture *f = canvas_move_current;
	f->valid = f->valid && scene == &f->scene;
	for (unsigned i = 0; i < f->length; ++i) {
		if (f->snapshot[i] && f->present[i] && !f->checked[i])
			f->valid = false;
	}
}

static obs_sceneitem_t *canvas_move_enum_first(obs_scene_t *scene)
{
	(void)scene;
	return canvas_move_present_from(0);
}

static obs_sceneitem_t *canvas_move_enum_next(obs_sceneitem_t *item)
{
	return canvas_move_present_from(canvas_move_item_index(item) + 1);
}

static void canvas_move_enum_addref(obs_sceneitem_t *item)
{
	canvas_move_current->snapshot[canvas_move_item_index(item)] = true;
}

static void canvas_move_enum_release(obs_sceneitem_t *item)
{
	(void)item;
}

static bool canvas_move_enum_removed(obs_sceneitem_t *item)
{
	canvas_move_current->checked[canvas_move_item_index(item)] = true;
	return false;
}

static const struct oracle_scene_enum_ops canvas_move_enum_ops = {
	.lock = canvas_move_enum_lock,
	.unlock = canvas_move_enum_unlock,
	.first = canvas_move_enum_first,
	.next = canvas_move_enum_next,
	.addref = canvas_move_enum_addref,
	.release = canvas_move_enum_release,
	.removed = canvas_move_enum_removed,
};

const struct oracle_scene_enum_ops *oracle_canvas_move_enum_ops(void)
{
	return canvas_move_current ? &canvas_move_enum_ops : NULL;
}

typedef void (*canvas_move_fn)(obs_scene_t *, obs_canvas_t *);
bool oracle_canvas_move_check(unsigned groups, unsigned length, bool reverse, bool same, unsigned flags,
			      canvas_move_fn ported);
bool oracle_canvas_move_check(unsigned groups, unsigned length, bool reverse, bool same, unsigned flags,
			      canvas_move_fn ported)
{
	if (length > CANVAS_MOVE_ITEMS)
		return false;
	struct canvas_move_fixture f;
	memset(&f, 0, sizeof(f));
	f.valid = true;
	f.length = length;
	f.canvases[0].flags = flags & 1 ? SCENE_REF : 0;
	f.canvases[1].flags = flags & 2 ? SCENE_REF : 0;
	for (unsigned i = 0; i < 2; ++i)
		f.weak[i].canvas = &f.canvases[i];
	for (unsigned i = 0; i < CANVAS_MOVE_SOURCES; ++i) {
		f.sources[i].canvas = &f.weak[0];
		f.sources[i].info.id = i >= 2 && (groups & (1u << (i - 2))) ? "group" : "scene";
	}
	f.scene.source = &f.sources[0];
	for (unsigned i = 0; i < length; ++i) {
		unsigned index = reverse ? length - i - 1 : i;
		f.items[i].source = &f.sources[index + 2];
		f.present[i] = true;
		f.observer[i] = strcmp(f.items[i].source->info.id, "group") == 0;
	}
	struct canvas_move_fixture initial;
	struct canvas_move_fixture expected;
	memcpy(&initial, &f, sizeof(f));
	canvas_move_current = &f;
	oracle_obs_canvas_move_scene(&f.scene, &f.canvases[same ? 0 : 1]);
	memcpy(&expected, &f, sizeof(f));
	memcpy(&f, &initial, sizeof(f));
	ported(&f.scene, &f.canvases[same ? 0 : 1]);
	bool valid = f.valid && memcmp(&f, &expected, sizeof(f)) == 0 &&
		     obs_canvas_move_scene_source(&f.scene) == f.scene.source;
	for (unsigned i = 0; i < length; ++i)
		valid = valid && obs_canvas_move_item_source(&f.items[i]) == f.items[i].source;
	canvas_move_current = NULL;
	return valid;
}
