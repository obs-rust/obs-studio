/* Tier 3: the unchanged scene_video_render() of
 * libobs/obs-scenes-video-render.c.h (#7302) as oracle_scene_video_render(),
 * against the Rust export obs_scene_video_render_run(). Both run on the same
 * real-layout scene, items and hide transitions and through the same
 * recording stand-ins for pthread_mutex_lock() and pthread_mutex_unlock()
 * (the scene's video mutex), scene_size_changed(),
 * update_transforms_and_prune_sources() (the size flag and group it got; it
 * prunes the script's removed items into the release list, as the real walk
 * does), gs_blend_state_push(), gs_reset_blend_state() and
 * gs_blend_state_pop(), os_atomic_load_bool() (any but an item's user_visible,
 * which is the Rust item state's, #7704),
 * scene_transition_active() (which item's hide transition), render_item()
 * and obs_sceneitem_release() (which item); the export goes through the
 * production adapter (libobs/obs-scenes-video-render-fields.c.h, compiled
 * here) with its release list storage on the probe's stack. Each call is
 * logged in order with the video lock and the blend depth at it. Planted
 * mutants of the original run through the same probe. No intentional
 * differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SVR_TLS __declspec(thread)
#else
#define SVR_TLS _Thread_local
#endif

#define SVR_ITEMS 6
#define SVR_LOG_MAX 96
#define SVR_NONE 0xffu

typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

enum svr_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_SIZE,
	OP_UPDATE,
	OP_PUSH,
	OP_RESET,
	OP_POP,
	OP_VISIBLE,
	OP_HIDE,
	OP_RENDER,
	OP_RELEASE,
	OP_LIST,
};

/* `struct Script` of scene_video_render_parity.rs. */
struct svr_script {
	/* The scene's list: item indices, SVR_NONE after the last. */
	uint8_t chain[SVR_ITEMS];
	uint32_t visible;
	uint32_t hide_active;
	uint32_t removed;
	bool is_group;
	bool size_changed;
};

struct svr_entry {
	int op;
	long long a;
	long long b;
	long long state;
};

struct svr_log {
	unsigned count;
	struct svr_entry entries[SVR_LOG_MAX];
};

struct svr_world {
	struct obs_scene scene;
	struct obs_scene_item items[SVR_ITEMS];
	struct obs_source transitions[SVR_ITEMS];
	const struct svr_script *script;
	struct svr_log *log;
	bool locked;
	int blend_depth;
};

static SVR_TLS struct svr_world *current;

static void record(int op, long long a, long long b)
{
	struct svr_log *log = current->log;
	if (log->count < SVR_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
		log->entries[log->count].state = (long long)current->locked | ((long long)current->blend_depth << 1);
	}
	log->count++;
}

static long long item_index(const struct obs_scene_item *item)
{
	for (long long i = 0; i < SVR_ITEMS; i++)
		if (item == &current->items[i])
			return i;
	return item ? -2 : -1;
}

/* 1 for the scene's video mutex, 2 for any other. */
static long long mutex_id(const pthread_mutex_t *mutex)
{
	return mutex == &current->scene.video_mutex ? 1 : 2;
}

static int rec_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex_id(mutex), 0);
	if (mutex_id(mutex) == 1)
		current->locked = true;
	return 0;
}

static int rec_unlock(pthread_mutex_t *mutex)
{
	if (mutex_id(mutex) == 1)
		current->locked = false;
	record(OP_UNLOCK, mutex_id(mutex), 0);
	return 0;
}

static bool rec_size_changed(obs_scene_t *scene)
{
	record(OP_SIZE, scene == &current->scene ? 0 : -2, 0);
	return current->script->size_changed;
}

/* As the real walk: the removed items leave the list for the release list. */
static void rec_update(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items, obs_sceneitem_t *group,
		       bool scene_size_changed)
{
	record(OP_UPDATE, (scene == &current->scene ? 0 : -2) + (group ? 10 : 0), scene_size_changed);
	struct obs_scene_item **link = &scene->first_item;
	while (*link) {
		struct obs_scene_item *item = *link;
		const long long index = item_index(item);
		if (index >= 0 && (current->script->removed >> index) & 1) {
			*link = item->next;
			item->next = NULL;
			da_push_back(*remove_items, &item);
		} else {
			link = &item->next;
		}
	}
}

static void rec_push(void)
{
	current->blend_depth++;
	record(OP_PUSH, 0, 0);
}

static void rec_reset(void)
{
	record(OP_RESET, 0, 0);
}

static void rec_pop(void)
{
	record(OP_POP, 0, 0);
	current->blend_depth--;
}

static bool rec_load_bool(const volatile bool *ptr)
{
	long long index = -2;
	for (long long i = 0; i < SVR_ITEMS; i++)
		if (ptr == &current->items[i].user_visible)
			index = i;
	/* An item's user_visible is the Rust item state's (#7704): the export
	 * reads it there, not through this atomic, so only other loads are
	 * events. Its effect, the items drawn, is logged either way. */
	if (index == -2)
		record(OP_VISIBLE, index, 0);
	return *ptr;
}

static bool rec_transition_active(obs_source_t *transition)
{
	long long index = transition ? -2 : -1;
	for (long long i = 0; i < SVR_ITEMS; i++)
		if (transition == &current->transitions[i])
			index = i;
	record(OP_HIDE, index, 0);
	return index >= 0 && (current->script->hide_active >> index) & 1;
}

static void rec_render(struct obs_scene_item *item)
{
	record(OP_RENDER, item_index(item), 0);
}

static void rec_release(obs_sceneitem_t *item)
{
	record(OP_RELEASE, item_index(item), 0);
}

/* Keep any command-line pthread renames for the code after this. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock rec_lock
#define pthread_mutex_unlock rec_unlock
#define scene_size_changed rec_size_changed
#define update_transforms_and_prune_sources rec_update
#define gs_blend_state_push rec_push
#define gs_reset_blend_state rec_reset
#define gs_blend_state_pop rec_pop
#define os_atomic_load_bool rec_load_bool
#define scene_transition_active rec_transition_active
#define render_item rec_render
#define obs_sceneitem_release rec_release

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define scene_video_render fields_scene_video_render
#include "libobs/obs-scenes-video-render-fields.c.h"
#undef scene_video_render

/* The original. */
#include "libobs/obs-scenes-video-render.c.h"

void oracle_scene_video_render(struct obs_scene_video_render_ctx *ctx, void *data, gs_effect_t *effect);
void oracle_scene_video_render(struct obs_scene_video_render_ctx *ctx, void *data, gs_effect_t *effect)
{
	(void)ctx;
	scene_video_render(data, effect);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_GROUP_WALKS,
	M_NO_WALK,
	M_SIZE_FLAG_DROPPED,
	M_WALK_AFTER_PUSH,
	M_NO_RESET,
	M_RENDER_HIDDEN,
	M_IGNORE_HIDE_TRANSITION,
	M_HIDE_ASKED_FIRST,
	M_RENDER_UNLOCKED,
	M_RELEASE_UNDER_LOCK,
	M_NO_RELEASE,
	M_STOP_AT_HIDDEN,
	M_POP_AFTER_UNLOCK,
	M_COUNT,
};

static SVR_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_render(void *data, gs_effect_t *effect)
{
	obs_scene_item_ptr_array_t remove_items;
	struct obs_scene *scene = data;
	struct obs_scene_item *item;

	da_init(remove_items);

	pthread_mutex_lock(&scene->video_mutex);

	if ((!scene->is_group || MUT(M_GROUP_WALKS)) && !MUT(M_NO_WALK) && !MUT(M_WALK_AFTER_PUSH)) {
		bool size_changed = scene_size_changed(scene);
		update_transforms_and_prune_sources(scene, &remove_items, NULL,
						    MUT(M_SIZE_FLAG_DROPPED) ? false : size_changed);
	}

	gs_blend_state_push();
	if (!MUT(M_NO_RESET))
		gs_reset_blend_state();

	if (MUT(M_WALK_AFTER_PUSH) && !scene->is_group) {
		bool size_changed = scene_size_changed(scene);
		update_transforms_and_prune_sources(scene, &remove_items, NULL, size_changed);
	}

	if (MUT(M_RENDER_UNLOCKED))
		pthread_mutex_unlock(&scene->video_mutex);

	item = scene->first_item;
	while (item) {
		bool draw;
		if (MUT(M_RENDER_HIDDEN))
			draw = true;
		else if (MUT(M_IGNORE_HIDE_TRANSITION))
			draw = os_atomic_load_bool(&item->user_visible);
		else if (MUT(M_HIDE_ASKED_FIRST))
			draw = scene_transition_active(item->hide_transition) ||
			       os_atomic_load_bool(&item->user_visible);
		else
			draw = os_atomic_load_bool(&item->user_visible) ||
			       scene_transition_active(item->hide_transition);
		if (draw)
			render_item(item);
		else if (MUT(M_STOP_AT_HIDDEN))
			break;

		item = item->next;
	}

	if (MUT(M_RENDER_UNLOCKED))
		pthread_mutex_lock(&scene->video_mutex);

	if (!MUT(M_POP_AFTER_UNLOCK))
		gs_blend_state_pop();

	if (MUT(M_RELEASE_UNDER_LOCK)) {
		for (size_t i = 0; i < remove_items.num; i++)
			obs_sceneitem_release(remove_items.array[i]);
	}

	pthread_mutex_unlock(&scene->video_mutex);

	if (MUT(M_POP_AFTER_UNLOCK))
		gs_blend_state_pop();

	if (!MUT(M_NO_RELEASE) && !MUT(M_RELEASE_UNDER_LOCK)) {
		for (size_t i = 0; i < remove_items.num; i++)
			obs_sceneitem_release(remove_items.array[i]);
	}
	da_free(remove_items);

	UNUSED_PARAMETER(effect);
}

static void mutant_entry(struct obs_scene_video_render_ctx *ctx, void *data, gs_effect_t *effect)
{
	(void)ctx;
	mutant_render(data, effect);
}

#undef MUT
#undef obs_sceneitem_release
#undef render_item
#undef scene_transition_active
#undef os_atomic_load_bool
#undef gs_blend_state_pop
#undef gs_reset_blend_state
#undef gs_blend_state_push
#undef update_transforms_and_prune_sources
#undef scene_size_changed
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef void (*render_fn)(struct obs_scene_video_render_ctx *ctx, void *data, gs_effect_t *effect);

unsigned oracle_scene_video_render_probe(render_fn actual, const struct svr_script *script);
unsigned oracle_scene_video_render_mutants(void);
unsigned oracle_scene_video_render_mutant_probe(unsigned index, const struct svr_script *script);

static void run(struct svr_log *log, render_fn render, const struct svr_script *script)
{
	struct svr_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->log = log;
	w->script = script;
	w->scene.is_group = script->is_group;

	struct obs_scene_item **next = &w->scene.first_item;
	for (unsigned i = 0; i < SVR_ITEMS && script->chain[i] < SVR_ITEMS; i++) {
		struct obs_scene_item *item = &w->items[script->chain[i]];
		item->parent = &w->scene;
		*next = item;
		next = &item->next;
	}
	*next = NULL;
	for (unsigned i = 0; i < SVR_ITEMS; i++) {
		w->items[i].user_visible = (script->visible >> i) & 1;
		w->items[i].hide_transition = &w->transitions[i];
	}

	/* The hybrid's release list storage, on this stack as on the
	 * adapter's; the original ignores it. */
	struct obs_scene_video_render_ctx ctx;
	render(&ctx, &w->scene, NULL);

	long long list = 0;
	unsigned n = 0;
	for (struct obs_scene_item *item = w->scene.first_item; item && n < SVR_ITEMS; item = item->next, n++)
		list = list * 8 + item_index(item) + 1;
	record(OP_LIST, list, n);

	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct svr_log *x, const struct svr_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SVR_LOG_MAX ? x->count : SVR_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct svr_entry *a = &x->entries[i];
		const struct svr_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->state != b->state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(render_fn expected, render_fn actual, const struct svr_script *script)
{
	struct svr_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > SVR_LOG_MAX || logs[1].count > SVR_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_video_render_probe(render_fn actual, const struct svr_script *script)
{
	return compare(oracle_scene_video_render, actual, script);
}

unsigned oracle_scene_video_render_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_video_render_mutant_probe(unsigned index, const struct svr_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_video_render, mutant_entry, script);
	current_mutant = -1;
	return result;
}
