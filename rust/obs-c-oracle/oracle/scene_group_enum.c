/* Original wrapper over real private layouts. The enumeration's steps record
 * which scene the walk locks; the callback records the param it gets. Tier 2
 * exercises the real enumerator. */
#include <string.h>
#include "obs-internal.h"
#include "obs-scene.h"
#include "scene_enum_items.h"

void oracle_obs_sceneitem_group_enum_items(obs_sceneitem_t *, bool (*)(obs_scene_t *, obs_sceneitem_t *, void *),
					   void *);
#define obs_sceneitem_group_enum_items oracle_obs_sceneitem_group_enum_items
#include "scene_group_enum.inc"
#undef obs_sceneitem_group_enum_items

typedef bool (*group_enum_callback)(obs_scene_t *, obs_sceneitem_t *, void *);
typedef void (*group_enum_port)(obs_sceneitem_t *, group_enum_callback, void *);
struct group_enum_trace {
	unsigned calls;
	unsigned visits;
	obs_scene_t *scene;
	void *param;
	long ids[3];
	bool valid;
};
struct group_enum_fixture {
	struct obs_scene scenes[2];
	struct obs_scene_item children[3];
	struct group_enum_trace trace;
	unsigned count;
	unsigned stop;
	void *expected_param;
};
#if defined(_MSC_VER)
static __declspec(thread) struct group_enum_fixture *group_enum_current;
#else
static _Thread_local struct group_enum_fixture *group_enum_current;
#endif

static bool group_enum_record(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	struct group_enum_fixture *f = group_enum_current;
	unsigned i = f->trace.visits++;
	if (i >= 3) {
		f->trace.valid = false;
		return false;
	}
	f->trace.valid = f->trace.valid && scene == f->trace.scene && param == f->expected_param &&
			 item == &f->children[i];
	f->trace.param = param;
	f->trace.ids[i] = (long)item->id; /* fixture ids originate from a long */
	return f->trace.visits != f->stop;
}

/* The scene enumeration's steps (oracle/scene_enum_items.h), shared by the
 * original wrapper and the Rust FFI, which both reach the Rust
 * obs_scene_enum_items(): the group's scene lists the first `count`
 * children. Only the lock is traced (the walks and the scene); references
 * are not counted here. It is not a second implementation of scene
 * snapshot/lifetime management. A NULL callback never reaches the lock. */
static void group_enum_lock(obs_scene_t *scene)
{
	struct group_enum_fixture *f = group_enum_current;
	f->trace.calls++;
	f->trace.scene = scene;
}

static void group_enum_unlock(obs_scene_t *scene)
{
	(void)scene;
}

static obs_sceneitem_t *group_enum_first(obs_scene_t *scene)
{
	(void)scene;
	struct group_enum_fixture *f = group_enum_current;
	return f->count ? &f->children[0] : NULL;
}

static obs_sceneitem_t *group_enum_next(obs_sceneitem_t *item)
{
	struct group_enum_fixture *f = group_enum_current;
	unsigned next = (unsigned)(item - f->children) + 1;
	return next < f->count ? &f->children[next] : NULL;
}

static void group_enum_ref(obs_sceneitem_t *item)
{
	(void)item;
}

static bool group_enum_removed(obs_sceneitem_t *item)
{
	(void)item;
	return false;
}

static const struct oracle_scene_enum_ops group_enum_ops = {
	.lock = group_enum_lock,
	.unlock = group_enum_unlock,
	.first = group_enum_first,
	.next = group_enum_next,
	.addref = group_enum_ref,
	.release = group_enum_ref,
	.removed = group_enum_removed,
};

const struct oracle_scene_enum_ops *oracle_group_enum_enum_ops(void)
{
	return group_enum_current ? &group_enum_ops : NULL;
}

unsigned oracle_scene_group_enum_probe(unsigned bits, long id, group_enum_port port);
unsigned oracle_scene_group_enum_probe(unsigned bits, long id, group_enum_port port)
{
	struct group_enum_fixture f = {0};
	struct obs_source source = {0};
	struct obs_scene_item group = {0};
	group.is_group = (bits & 1) != 0;
	group.selected = (bits & 2) != 0;
	group.removed = (bits & 4) != 0;
	group.id = id;
	source.context.data = (bits & 8) ? &f.scenes[(bits >> 4) & 1] : NULL;
	group.source = (group.is_group || (bits & 2)) ? &source : NULL;
	f.count = (bits >> 5) % 4;
	f.stop = (bits >> 7) % 4;
	f.expected_param = (bits & 512) ? &id : NULL;
	for (unsigned i = 0; i < 3; i++)
		f.children[i].id = id;
	group_enum_callback callback = (bits & 1024) ? NULL : group_enum_record;
	obs_sceneitem_t *item = (bits & 2048) ? NULL : &group;
	unsigned char before_group[sizeof(group)], before_source[sizeof(source)], before_scenes[sizeof(f.scenes)],
		before_children[sizeof(f.children)];
	memcpy(before_group, &group, sizeof(group));
	memcpy(before_source, &source, sizeof(source));
	memcpy(before_scenes, f.scenes, sizeof(f.scenes));
	memcpy(before_children, f.children, sizeof(f.children));
	unsigned result = 0;
	group_enum_current = &f;
	for (unsigned repeat = 0; repeat < 2; repeat++) {
		f.trace = (struct group_enum_trace){.valid = true};
		oracle_obs_sceneitem_group_enum_items(item, callback, f.expected_param);
		struct group_enum_trace expected = f.trace;
		f.trace = (struct group_enum_trace){.valid = true};
		port(item, callback, f.expected_param);
		if (f.trace.calls != expected.calls || f.trace.visits != expected.visits ||
		    f.trace.scene != expected.scene || f.trace.param != expected.param || !f.trace.valid ||
		    memcmp(f.trace.ids, expected.ids, sizeof(expected.ids)))
			result |= 1;
		if (memcmp(before_group, &group, sizeof(group)) || memcmp(before_source, &source, sizeof(source)) ||
		    memcmp(before_scenes, f.scenes, sizeof(f.scenes)) ||
		    memcmp(before_children, f.children, sizeof(f.children)))
			result |= 2;
	}
	group_enum_current = NULL;
	return result;
}
