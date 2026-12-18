/* Tier 3: the unchanged remove_all_items() of
 * libobs/obs-scenes-remove-all-items.c.h (#7184) as
 * oracle_scene_remove_all_items(), against the Rust export
 * obs_scene_remove_all_items(). Both run on the same real-layout scene and
 * items and through the same recording stand-ins for pthread_mutex_lock()
 * and pthread_mutex_unlock() (the scene's video or audio mutex, under
 * full_lock() and full_unlock() as obs-scene.c.h defines them),
 * obs_sceneitem_remove_internal() (which item; it unlinks the item and
 * clears its next, as detach_sceneitem() does) and obs_sceneitem_release()
 * (which item); the export goes through the production adapter
 * (libobs/obs-scenes-remove-all-items-fields.c.h, compiled here). Each call
 * is logged in order with the scene's locks held at it; after the walk the
 * scene's list is logged. Planted mutants of the original run through the
 * same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define RMALL_TLS __declspec(thread)
#else
#define RMALL_TLS _Thread_local
#endif

#define RMALL_ITEMS 6
#define RMALL_LOG_MAX 64
#define RMALL_NONE 0xffu

typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

enum rmall_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_REMOVE,
	OP_RELEASE,
	OP_LIST,
};

/* `struct Script` of scene_remove_all_items_parity.rs. */
struct rmall_script {
	/* The scene's list: item indices, RMALL_NONE after the last. */
	uint8_t chain[RMALL_ITEMS];
};

struct rmall_entry {
	int op;
	long long a;
	long long b;
	long long locks;
};

struct rmall_log {
	unsigned count;
	struct rmall_entry entries[RMALL_LOG_MAX];
};

struct rmall_world {
	struct obs_scene scene;
	struct obs_scene_item items[RMALL_ITEMS];
	struct rmall_log *log;
	unsigned locked;
};

static RMALL_TLS struct rmall_world *current;

static void record(int op, long long a, long long b)
{
	struct rmall_log *log = current->log;
	if (log->count < RMALL_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
		log->entries[log->count].locks = current->locked;
	}
	log->count++;
}

static long long item_index(const struct obs_scene_item *item)
{
	for (long long i = 0; i < RMALL_ITEMS; i++)
		if (item == &current->items[i])
			return i;
	return item ? -2 : -1;
}

/* The video mutex is bit 0, the audio mutex bit 1, any other bit 2. */
static unsigned mutex_bit(const pthread_mutex_t *mutex)
{
	if (mutex == &current->scene.video_mutex)
		return 1;
	if (mutex == &current->scene.audio_mutex)
		return 2;
	return 4;
}

static int rec_lock(pthread_mutex_t *mutex)
{
	const unsigned bit = mutex_bit(mutex);
	record(OP_LOCK, bit, 0);
	current->locked |= bit;
	return 0;
}

static int rec_unlock(pthread_mutex_t *mutex)
{
	const unsigned bit = mutex_bit(mutex);
	current->locked &= ~bit;
	record(OP_UNLOCK, bit, 0);
	return 0;
}

static void rec_remove_internal(obs_sceneitem_t *item)
{
	record(OP_REMOVE, item_index(item), 0);
	for (struct obs_scene_item **link = &current->scene.first_item; *link; link = &(*link)->next) {
		if (*link == item) {
			*link = item->next;
			item->next = NULL;
			item->parent = NULL;
			return;
		}
	}
}

static void rec_release(obs_sceneitem_t *item)
{
	record(OP_RELEASE, item_index(item), item->next != NULL);
}

/* Keep any command-line pthread renames for the code after this. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock rec_lock
#define pthread_mutex_unlock rec_unlock
#define obs_sceneitem_remove_internal rec_remove_internal
#define obs_sceneitem_release rec_release

/* full_lock() and full_unlock() as obs-scene.c.h defines them. */
static inline void full_lock(struct obs_scene *scene)
{
	pthread_mutex_lock(&scene->video_mutex);
	pthread_mutex_lock(&scene->audio_mutex);
}

static inline void full_unlock(struct obs_scene *scene)
{
	pthread_mutex_unlock(&scene->audio_mutex);
	pthread_mutex_unlock(&scene->video_mutex);
}

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define remove_all_items fields_remove_all_items
#include "libobs/obs-scenes-remove-all-items-fields.c.h"
#undef remove_all_items

/* The original. */
#include "libobs/obs-scenes-remove-all-items.c.h"

void oracle_scene_remove_all_items(obs_scene_t *scene);
void oracle_scene_remove_all_items(obs_scene_t *scene)
{
	remove_all_items(scene);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NEXT_AFTER_REMOVE,
	M_RELEASE_IN_LOOP,
	M_NO_RELEASE,
	M_RELEASE_BEFORE_UNLOCK,
	M_RELEASE_REVERSED,
	M_UNLOCK_BEFORE_WALK,
	M_VIDEO_LOCK_ONLY,
	M_UNLOCK_ORDER,
	M_SKIP_LAST,
	M_RELEASE_FIRST_TWICE,
	M_COUNT,
};

static RMALL_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_entry(obs_scene_t *scene)
{
	struct obs_scene_item *item;
	obs_scene_item_ptr_array_t items;

	da_init(items);

	pthread_mutex_lock(&scene->video_mutex);
	if (!MUT(M_VIDEO_LOCK_ONLY))
		pthread_mutex_lock(&scene->audio_mutex);

	if (MUT(M_UNLOCK_BEFORE_WALK)) {
		pthread_mutex_unlock(&scene->audio_mutex);
		pthread_mutex_unlock(&scene->video_mutex);
	}

	item = scene->first_item;

	while (item) {
		struct obs_scene_item *del_item = item;
		if (MUT(M_SKIP_LAST) && !item->next)
			break;
		if (!MUT(M_NEXT_AFTER_REMOVE))
			item = item->next;

		obs_sceneitem_remove_internal(del_item);
		if (MUT(M_NEXT_AFTER_REMOVE))
			item = del_item->next;
		if (MUT(M_RELEASE_IN_LOOP))
			obs_sceneitem_release(del_item);
		else
			da_push_back(items, &del_item);
	}

	if (MUT(M_RELEASE_BEFORE_UNLOCK))
		for (size_t i = 0; i < items.num; i++)
			obs_sceneitem_release(items.array[i]);

	if (!MUT(M_UNLOCK_BEFORE_WALK)) {
		if (MUT(M_UNLOCK_ORDER)) {
			pthread_mutex_unlock(&scene->video_mutex);
			pthread_mutex_unlock(&scene->audio_mutex);
		} else {
			if (!MUT(M_VIDEO_LOCK_ONLY))
				pthread_mutex_unlock(&scene->audio_mutex);
			pthread_mutex_unlock(&scene->video_mutex);
		}
	}

	if (!MUT(M_NO_RELEASE) && !MUT(M_RELEASE_BEFORE_UNLOCK)) {
		if (MUT(M_RELEASE_REVERSED)) {
			for (size_t i = items.num; i > 0; i--)
				obs_sceneitem_release(items.array[i - 1]);
		} else {
			for (size_t i = 0; i < items.num; i++)
				obs_sceneitem_release(items.array[i]);
		}
		if (MUT(M_RELEASE_FIRST_TWICE) && items.num)
			obs_sceneitem_release(items.array[0]);
	}
	da_free(items);
}

#undef MUT
#undef obs_sceneitem_release
#undef obs_sceneitem_remove_internal
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef void (*walk_fn)(obs_scene_t *scene);

unsigned oracle_scene_remove_all_items_probe(walk_fn actual, const struct rmall_script *script);
unsigned oracle_scene_remove_all_items_mutants(void);
unsigned oracle_scene_remove_all_items_mutant_probe(unsigned index, const struct rmall_script *script);

static void run(struct rmall_log *log, walk_fn walk, const struct rmall_script *script)
{
	struct rmall_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->log = log;

	struct obs_scene_item **next = &w->scene.first_item;
	for (unsigned i = 0; i < RMALL_ITEMS && script->chain[i] < RMALL_ITEMS; i++) {
		struct obs_scene_item *item = &w->items[script->chain[i]];
		item->parent = &w->scene;
		*next = item;
		next = &item->next;
	}
	*next = NULL;

	walk(&w->scene);

	long long list = 0;
	unsigned n = 0;
	for (struct obs_scene_item *item = w->scene.first_item; item && n < RMALL_ITEMS; item = item->next, n++)
		list = list * 8 + item_index(item) + 1;
	record(OP_LIST, list, n);

	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct rmall_log *x, const struct rmall_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < RMALL_LOG_MAX ? x->count : RMALL_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct rmall_entry *a = &x->entries[i];
		const struct rmall_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->locks != b->locks)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(walk_fn expected, walk_fn actual, const struct rmall_script *script)
{
	struct rmall_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > RMALL_LOG_MAX || logs[1].count > RMALL_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_remove_all_items_probe(walk_fn actual, const struct rmall_script *script)
{
	return compare(oracle_scene_remove_all_items, actual, script);
}

unsigned oracle_scene_remove_all_items_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_remove_all_items_mutant_probe(unsigned index, const struct rmall_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_remove_all_items, mutant_entry, script);
	current_mutant = -1;
	return result;
}
