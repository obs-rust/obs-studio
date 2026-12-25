/* Tier 3: the unchanged update_transforms_and_prune_sources() of
 * libobs/obs-scenes-update-transforms.c.h (#7178) as
 * oracle_scene_update_transforms(), against the Rust export
 * obs_scene_update_transforms_and_prune_sources(). Both run on the same
 * real-layout scenes, items and sources (a top scene and up to two group
 * scenes) and through the same recording stand-ins for
 * pthread_mutex_lock() and pthread_mutex_unlock() (which scene's video
 * mutex), os_atomic_load_bool() (which group item's flag),
 * obs_source_removed() (which item's source), obs_sceneitem_remove_internal()
 * (which item; it unlinks the item and clears its next, as
 * detach_sceneitem() does), item_needs_transform_update() and
 * update_item_transform() (which item, and the flag each got) and
 * resize_group() (which group item, and the flag); the export goes through
 * the production adapter (libobs/obs-scenes-update-transforms-fields.c.h,
 * compiled here). Each call is logged in order with the video locks held at
 * it; after the walk each scene's list and the release list are logged.
 * Planted mutants of the original run through the same probe. No
 * intentional differences; the adapter's audio lock around the unlink
 * (#7764) is not logged. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SUT_TLS __declspec(thread)
#else
#define SUT_TLS _Thread_local
#endif

#define SUT_ITEMS 6
#define SUT_SCENES 3
#define SUT_LOG_MAX 160
#define SUT_NONE 0xffu

typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

enum sut_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_FLAG,
	OP_REMOVED,
	OP_REMOVE,
	OP_NEEDS,
	OP_UPDATE,
	OP_RESIZE,
	OP_LIST,
	OP_RELEASE_LIST,
};

/* `struct Script` of scene_update_transforms_parity.rs. */
struct sut_script {
	/* Each scene's list: item indices, SUT_NONE after the last. */
	uint8_t chains[SUT_SCENES][SUT_ITEMS];
	/* The scene a group item owns, SUT_NONE for an item that is not a
	 * group. */
	uint8_t group_of[SUT_ITEMS];
	uint32_t removed;
	uint32_t needs;
	uint32_t flags;
	bool scene_size_changed;
};

struct sut_entry {
	int op;
	long long a;
	long long b;
	long long locks;
};

struct sut_log {
	unsigned count;
	struct sut_entry entries[SUT_LOG_MAX];
};

struct sut_world {
	struct obs_scene scenes[SUT_SCENES];
	struct obs_scene_item items[SUT_ITEMS];
	struct obs_source sources[SUT_ITEMS];
	const struct sut_script *script;
	struct sut_log *log;
	unsigned locked;
};

static SUT_TLS struct sut_world *current;

static void record(int op, long long a, long long b)
{
	struct sut_log *log = current->log;
	if (log->count < SUT_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
		log->entries[log->count].locks = current->locked;
	}
	log->count++;
}

static long long item_index(const struct obs_scene_item *item)
{
	for (long long i = 0; i < SUT_ITEMS; i++)
		if (item == &current->items[i])
			return i;
	return item ? -2 : -1;
}

static long long source_index(const obs_source_t *source)
{
	for (long long i = 0; i < SUT_ITEMS; i++)
		if (source == &current->sources[i])
			return i;
	return source ? -2 : -1;
}

/* Scene k's video mutex is bit k; 1 << SUT_SCENES for any other mutex. */
static unsigned mutex_bit(const pthread_mutex_t *mutex)
{
	for (unsigned k = 0; k < SUT_SCENES; k++)
		if (mutex == &current->scenes[k].video_mutex)
			return 1u << k;
	return 1u << SUT_SCENES;
}

/* The adapter takes the item's scene's audio lock around the unlink
 * (#7764); the original calls the unlink stand-in directly. That lock is the
 * adapter's, not the walk's (test_scene_prune_audio_lock covers it), so a
 * scene's audio mutex is not logged. */
static bool is_audio_mutex(const pthread_mutex_t *mutex)
{
	for (unsigned k = 0; k < SUT_SCENES; k++)
		if (mutex == &current->scenes[k].audio_mutex)
			return true;
	return false;
}

static int rec_lock(pthread_mutex_t *mutex)
{
	if (is_audio_mutex(mutex))
		return 0;
	const unsigned bit = mutex_bit(mutex);
	record(OP_LOCK, bit, 0);
	current->locked |= bit;
	return 0;
}

static int rec_unlock(pthread_mutex_t *mutex)
{
	if (is_audio_mutex(mutex))
		return 0;
	const unsigned bit = mutex_bit(mutex);
	current->locked &= ~bit;
	record(OP_UNLOCK, bit, 0);
	return 0;
}

static bool rec_load_bool(const volatile bool *ptr)
{
	long long index = -2;
	for (long long i = 0; i < SUT_ITEMS; i++)
		if (ptr == &current->items[i].update_group_resize)
			index = i;
	record(OP_FLAG, index, 0);
	return *ptr;
}

static bool rec_removed(const obs_source_t *source)
{
	const long long index = source_index(source);
	record(OP_REMOVED, index, 0);
	return index >= 0 && (current->script->removed >> index) & 1;
}

static void rec_remove_internal(obs_sceneitem_t *item)
{
	record(OP_REMOVE, item_index(item), 0);
	for (unsigned k = 0; k < SUT_SCENES; k++) {
		for (struct obs_scene_item **link = &current->scenes[k].first_item; *link; link = &(*link)->next) {
			if (*link == item) {
				*link = item->next;
				item->next = NULL;
				return;
			}
		}
	}
}

static bool rec_needs(struct obs_scene_item *item, bool scene_size_changed)
{
	const long long index = item_index(item);
	record(OP_NEEDS, index, scene_size_changed);
	return index >= 0 && (current->script->needs >> index) & 1;
}

static void rec_update(struct obs_scene_item *item, bool update_tex)
{
	record(OP_UPDATE, item_index(item), update_tex);
}

static void rec_resize(obs_sceneitem_t *group, bool scene_resize)
{
	record(OP_RESIZE, item_index(group), scene_resize);
}

/* Keep any command-line pthread renames for the code after this. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock rec_lock
#define pthread_mutex_unlock rec_unlock
#define os_atomic_load_bool rec_load_bool
#define obs_source_removed rec_removed
#define obs_sceneitem_remove_internal rec_remove_internal
#define item_needs_transform_update rec_needs
#define update_item_transform rec_update
#define resize_group rec_resize

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define update_transforms_and_prune_sources fields_update_transforms_and_prune_sources
#include "libobs/obs-scenes-update-transforms-fields.c.h"
#undef update_transforms_and_prune_sources

/* The original. */
#include "libobs/obs-scenes-update-transforms.c.h"

void oracle_scene_update_transforms(obs_scene_t *scene, void *remove_items, obs_sceneitem_t *group,
				    bool scene_size_changed);
void oracle_scene_update_transforms(obs_scene_t *scene, void *remove_items, obs_sceneitem_t *group,
				    bool scene_size_changed)
{
	update_transforms_and_prune_sources(scene, remove_items, group, scene_size_changed);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NEXT_AFTER_REMOVE,
	M_NO_PUSH,
	M_REMOVED_NO_REBUILD,
	M_REMOVED_FALLS_THROUGH,
	M_NO_RECURSE,
	M_RECURSE_UNLOCKED,
	M_RECURSE_NO_SIZE_FLAG,
	M_RECURSE_NO_GROUP,
	M_UPDATE_BEFORE_RECURSE,
	M_UPDATE_NO_REBUILD,
	M_UPDATE_NO_TEX,
	M_NEEDS_NO_SIZE_FLAG,
	M_FLAG_IGNORED,
	M_RESIZE_ALWAYS,
	M_RESIZE_NO_SIZE_FLAG,
	M_COUNT,
};

static SUT_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_walk(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items, obs_sceneitem_t *group_sceneitem,
			bool scene_size_changed)
{
	struct obs_scene_item *item = scene->first_item;
	bool rebuild_group = group_sceneitem && !MUT(M_FLAG_IGNORED) &&
			     os_atomic_load_bool(&group_sceneitem->update_group_resize);

	while (item) {
		if (obs_source_removed(item->source)) {
			struct obs_scene_item *del_item = item;
			if (!MUT(M_NEXT_AFTER_REMOVE))
				item = item->next;

			obs_sceneitem_remove_internal(del_item);
			if (MUT(M_NEXT_AFTER_REMOVE))
				item = del_item->next;
			if (!MUT(M_NO_PUSH))
				da_push_back(*remove_items, &del_item);
			if (!MUT(M_REMOVED_NO_REBUILD))
				rebuild_group = true;
			if (!MUT(M_REMOVED_FALLS_THROUGH))
				continue;
			if (!item)
				break;
		}

		bool needs = false;
		if (MUT(M_UPDATE_BEFORE_RECURSE))
			needs = item_needs_transform_update(item, scene_size_changed);

		if (item->is_group && !MUT(M_NO_RECURSE)) {
			obs_scene_t *group_scene = item->source->context.data;

			if (!MUT(M_RECURSE_UNLOCKED))
				pthread_mutex_lock(&group_scene->video_mutex);
			mutant_walk(group_scene, remove_items, MUT(M_RECURSE_NO_GROUP) ? NULL : item,
				    MUT(M_RECURSE_NO_SIZE_FLAG) ? false : scene_size_changed);
			if (!MUT(M_RECURSE_UNLOCKED))
				pthread_mutex_unlock(&group_scene->video_mutex);
		}

		if (!MUT(M_UPDATE_BEFORE_RECURSE))
			needs = item_needs_transform_update(item,
							    MUT(M_NEEDS_NO_SIZE_FLAG) ? false : scene_size_changed);
		if (needs) {
			update_item_transform(item, !MUT(M_UPDATE_NO_TEX));
			if (!MUT(M_UPDATE_NO_REBUILD))
				rebuild_group = true;
		}

		item = item->next;
	}

	if ((rebuild_group || MUT(M_RESIZE_ALWAYS)) && group_sceneitem)
		resize_group(group_sceneitem, MUT(M_RESIZE_NO_SIZE_FLAG) ? false : scene_size_changed);
}

static void mutant_entry(obs_scene_t *scene, void *remove_items, obs_sceneitem_t *group, bool scene_size_changed)
{
	mutant_walk(scene, remove_items, group, scene_size_changed);
}

#undef MUT
#undef resize_group
#undef update_item_transform
#undef item_needs_transform_update
#undef obs_sceneitem_remove_internal
#undef obs_source_removed
#undef os_atomic_load_bool
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef void (*walk_fn)(obs_scene_t *scene, void *remove_items, obs_sceneitem_t *group, bool scene_size_changed);

unsigned oracle_scene_update_transforms_probe(walk_fn actual, const struct sut_script *script);
unsigned oracle_scene_update_transforms_mutants(void);
unsigned oracle_scene_update_transforms_mutant_probe(unsigned index, const struct sut_script *script);

static void link_chain(unsigned k)
{
	const uint8_t *chain = current->script->chains[k];
	struct obs_scene_item **next = &current->scenes[k].first_item;
	for (unsigned i = 0; i < SUT_ITEMS && chain[i] < SUT_ITEMS; i++) {
		struct obs_scene_item *item = &current->items[chain[i]];
		item->parent = &current->scenes[k];
		*next = item;
		next = &item->next;
	}
	*next = NULL;
}

static void run(struct sut_log *log, walk_fn walk, const struct sut_script *script)
{
	struct sut_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->log = log;
	w->script = script;
	for (unsigned k = 0; k < SUT_SCENES; k++)
		link_chain(k);
	for (unsigned i = 0; i < SUT_ITEMS; i++) {
		struct obs_scene_item *item = &w->items[i];
		item->source = &w->sources[i];
		item->update_group_resize = (script->flags >> i) & 1;
		if (script->group_of[i] < SUT_SCENES) {
			item->is_group = true;
			w->sources[i].context.data = &w->scenes[script->group_of[i]];
		}
	}

	obs_scene_item_ptr_array_t remove_items;
	da_init(remove_items);

	/* As scene_video_render() calls it: the top scene locked, no group. */
	w->locked = 1;
	walk(&w->scenes[0], &remove_items, NULL, script->scene_size_changed);

	for (unsigned k = 0; k < SUT_SCENES; k++) {
		long long list = 0;
		unsigned n = 0;
		for (struct obs_scene_item *item = w->scenes[k].first_item; item && n < SUT_ITEMS;
		     item = item->next, n++)
			list = list * 8 + item_index(item) + 1;
		record(OP_LIST, list, n);
	}
	long long released = 0;
	for (size_t i = 0; i < remove_items.num && i < SUT_ITEMS; i++)
		released = released * 8 + item_index(remove_items.array[i]) + 1;
	record(OP_RELEASE_LIST, released, (long long)remove_items.num);

	da_free(remove_items);
	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sut_log *x, const struct sut_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SUT_LOG_MAX ? x->count : SUT_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sut_entry *a = &x->entries[i];
		const struct sut_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->locks != b->locks)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(walk_fn expected, walk_fn actual, const struct sut_script *script)
{
	struct sut_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > SUT_LOG_MAX || logs[1].count > SUT_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_update_transforms_probe(walk_fn actual, const struct sut_script *script)
{
	return compare(oracle_scene_update_transforms, actual, script);
}

unsigned oracle_scene_update_transforms_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_update_transforms_mutant_probe(unsigned index, const struct sut_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_update_transforms, mutant_entry, script);
	current_mutant = -1;
	return result;
}
