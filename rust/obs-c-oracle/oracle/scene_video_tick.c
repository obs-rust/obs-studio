/* Tier 3: the unchanged scene_video_tick() of
 * libobs/obs-scene-video-tick.c.h (#7164) as oracle_scene_video_tick(),
 * against the Rust export obs_scene_video_tick(). Both run on the same
 * real-layout scene and items and through the same recording stand-ins for
 * pthread_mutex_lock() and pthread_mutex_unlock() (which mutex of the
 * scene), gs_texrender_reset() (which item's texrender),
 * obs_source_active() (whether it is the scene's own source) and
 * apply_scene_item_audio_actions() (which item, and the buffer, time and
 * rate it got); the export goes through the production adapter
 * (libobs/obs-scene-video-tick-fields.c.h, compiled here). Each call is
 * logged in order; after the tick the scene's list and every item's
 * texrender are logged.
 *
 * A script may relink the scene's list, or swap texrenders in and out,
 * when a lock is taken or released, as another thread could, so a read of
 * the list or of a texrender moved across a lock differs. Planted mutants
 * of the original run through the same probe. No intentional differences. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SVT_TLS __declspec(thread)
#else
#define SVT_TLS _Thread_local
#endif

#define SVT_ITEMS 5
#define SVT_LOG_MAX 128
#define SVT_NONE 0xffu

enum svt_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_RESET,
	OP_ACTIVE,
	OP_APPLY,
	OP_APPLY_ARGS,
	OP_LIST,
	OP_TEXRENDER,
};

/* Which lock event a relink or a texrender swap happens on. */
enum svt_event {
	EV_NONE,
	EV_VIDEO_LOCK,
	EV_VIDEO_UNLOCK,
	EV_AUDIO_LOCK,
	EV_AUDIO_UNLOCK,
};

/* `struct Chain` of scene_video_tick_parity.rs: up to SVT_ITEMS item
 * indices, SVT_NONE after the last. */
struct svt_chain {
	uint8_t items[SVT_ITEMS];
};

/* `struct Script` of scene_video_tick_parity.rs. */
struct svt_script {
	struct svt_chain chain;
	uint32_t texrenders;
	bool active;
	uint32_t relink_event;
	struct svt_chain relink;
	uint32_t swap_event;
	uint32_t swap_texrenders;
};

struct svt_entry {
	int op;
	long long a;
	long long b;
};

struct svt_log {
	unsigned count;
	struct svt_entry entries[SVT_LOG_MAX];
};

struct svt_world {
	struct obs_scene scene;
	struct obs_scene_item items[SVT_ITEMS];
	/* The texrenders are never dereferenced: only their addresses. */
	char texrenders[SVT_ITEMS];
	struct obs_source source;
	const struct svt_script *script;
	struct svt_log *log;
	bool relinked;
	bool swapped;
};

static SVT_TLS struct svt_world *current;

static void record(int op, long long a, long long b)
{
	struct svt_log *log = current->log;
	if (log->count < SVT_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
	}
	log->count++;
}

static long long item_index(const struct obs_scene_item *item)
{
	for (long long i = 0; i < SVT_ITEMS; i++)
		if (item == &current->items[i])
			return i;
	return item ? -2 : -1;
}

static void link_chain(const struct svt_chain *chain)
{
	struct obs_scene_item **next = &current->scene.first_item;
	for (unsigned i = 0; i < SVT_ITEMS && chain->items[i] < SVT_ITEMS; i++) {
		*next = &current->items[chain->items[i]];
		next = &(*next)->next;
	}
	*next = NULL;
}

static void set_texrenders(uint32_t mask)
{
	for (unsigned i = 0; i < SVT_ITEMS; i++)
		current->items[i].item_render = (mask >> i) & 1 ? (gs_texrender_t *)&current->texrenders[i] : NULL;
}

static void lock_event(enum svt_event event)
{
	const struct svt_script *s = current->script;
	if (!current->relinked && s->relink_event == (uint32_t)event) {
		current->relinked = true;
		link_chain(&s->relink);
	}
	if (!current->swapped && s->swap_event == (uint32_t)event) {
		current->swapped = true;
		set_texrenders(s->swap_texrenders);
	}
}

/* 1 the scene's video mutex, 2 its audio mutex, 0 any other. */
static long long mutex_id(const pthread_mutex_t *mutex)
{
	if (mutex == &current->scene.video_mutex)
		return 1;
	if (mutex == &current->scene.audio_mutex)
		return 2;
	return 0;
}

static int rec_lock(pthread_mutex_t *mutex)
{
	const long long id = mutex_id(mutex);
	record(OP_LOCK, id, 0);
	lock_event(id == 1 ? EV_VIDEO_LOCK : id == 2 ? EV_AUDIO_LOCK : EV_NONE);
	return 0;
}

static int rec_unlock(pthread_mutex_t *mutex)
{
	const long long id = mutex_id(mutex);
	record(OP_UNLOCK, id, 0);
	lock_event(id == 1 ? EV_VIDEO_UNLOCK : id == 2 ? EV_AUDIO_UNLOCK : EV_NONE);
	return 0;
}

static void rec_reset(gs_texrender_t *texrender)
{
	long long index = texrender ? -2 : -1;
	for (long long i = 0; i < SVT_ITEMS; i++)
		if ((char *)texrender == &current->texrenders[i])
			index = i;
	record(OP_RESET, index, 0);
}

static bool rec_active(const obs_source_t *source)
{
	record(OP_ACTIVE, source == &current->source, 0);
	return current->script->active;
}

static void rec_apply(struct obs_scene_item *item, float *buf, uint64_t ts, size_t sample_rate)
{
	record(OP_APPLY, item_index(item), buf != NULL);
	record(OP_APPLY_ARGS, (long long)ts, (long long)sample_rate);
}

/* Keep any command-line pthread renames for the code after this. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock rec_lock
#define pthread_mutex_unlock rec_unlock
#define gs_texrender_reset rec_reset
#define obs_source_active rec_active
#define apply_scene_item_audio_actions rec_apply

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define scene_video_tick fields_scene_video_tick
#include "libobs/obs-scene-video-tick-fields.c.h"
#undef scene_video_tick

/* The original. */
#include "libobs/obs-scene-video-tick.c.h"

void oracle_scene_video_tick(void *data, float seconds);
void oracle_scene_video_tick(void *data, float seconds)
{
	scene_video_tick(data, seconds);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NO_RESET,
	M_RESET_WITHOUT_CHECK,
	M_RESET_FIRST_ONLY,
	M_RESET_AFTER_UNLOCK,
	M_ACTIVE_INVERTED,
	M_ACTIVE_UNDER_VIDEO_LOCK,
	M_APPLY_ALWAYS,
	M_NO_AUDIO_LOCK,
	M_APPLY_UNDER_VIDEO_LOCK,
	M_SECOND_WALK_EARLY_FIRST,
	M_FIRST_BEFORE_VIDEO_LOCK,
	M_APPLY_SKIPS_FIRST,
	M_APPLY_FIRST_ONLY,
	M_APPLY_WITH_TIME,
	M_COUNT,
};

static SVT_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_tick(void *data, float seconds)
{
	struct obs_scene *scene = data;
	struct obs_scene_item *item;
	struct obs_scene_item *early_first;

	if (MUT(M_FIRST_BEFORE_VIDEO_LOCK)) {
		item = scene->first_item;
		pthread_mutex_lock(&scene->video_mutex);
	} else {
		pthread_mutex_lock(&scene->video_mutex);
		item = scene->first_item;
	}
	early_first = item;
	if (MUT(M_RESET_AFTER_UNLOCK))
		pthread_mutex_unlock(&scene->video_mutex);
	while (item) {
		if (MUT(M_RESET_WITHOUT_CHECK) || item->item_render) {
			if (!MUT(M_NO_RESET))
				gs_texrender_reset(item->item_render);
		}
		if (MUT(M_RESET_FIRST_ONLY))
			break;
		item = item->next;
	}
	bool active = false;
	if (MUT(M_ACTIVE_UNDER_VIDEO_LOCK))
		active = obs_source_active(scene->source);
	if (!MUT(M_RESET_AFTER_UNLOCK))
		pthread_mutex_unlock(&scene->video_mutex);
	if (!MUT(M_ACTIVE_UNDER_VIDEO_LOCK))
		active = obs_source_active(scene->source);
	if (MUT(M_ACTIVE_INVERTED))
		active = !active;

	if (!active || MUT(M_APPLY_ALWAYS)) {
		pthread_mutex_t *mutex = MUT(M_APPLY_UNDER_VIDEO_LOCK) ? &scene->video_mutex : &scene->audio_mutex;
		if (!MUT(M_NO_AUDIO_LOCK))
			pthread_mutex_lock(mutex);
		item = MUT(M_SECOND_WALK_EARLY_FIRST) ? early_first : scene->first_item;
		if (MUT(M_APPLY_SKIPS_FIRST) && item)
			item = item->next;
		for (; item; item = item->next) {
			apply_scene_item_audio_actions(item, NULL, MUT(M_APPLY_WITH_TIME) ? 1 : 0, 0);
			if (MUT(M_APPLY_FIRST_ONLY))
				break;
		}
		if (!MUT(M_NO_AUDIO_LOCK))
			pthread_mutex_unlock(mutex);
	}

	UNUSED_PARAMETER(seconds);
}

#undef MUT
#undef apply_scene_item_audio_actions
#undef obs_source_active
#undef gs_texrender_reset
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

typedef void (*tick_fn)(void *data, float seconds);

unsigned oracle_scene_video_tick_probe(tick_fn actual, const struct svt_script *script);
unsigned oracle_scene_video_tick_mutants(void);
unsigned oracle_scene_video_tick_mutant_probe(unsigned index, const struct svt_script *script);

static void run(struct svt_log *log, tick_fn tick, const struct svt_script *script)
{
	struct svt_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->log = log;
	w->script = script;
	w->scene.source = &w->source;
	for (unsigned i = 0; i < SVT_ITEMS; i++)
		w->items[i].parent = &w->scene;
	link_chain(&script->chain);
	set_texrenders(script->texrenders);

	tick(&w->scene, 1.0f / 30.0f);

	long long list = 0;
	unsigned n = 0;
	for (struct obs_scene_item *item = w->scene.first_item; item && n < SVT_ITEMS; item = item->next, n++)
		list = list * 8 + item_index(item) + 1;
	record(OP_LIST, list, n);
	for (unsigned i = 0; i < SVT_ITEMS; i++)
		record(OP_TEXRENDER, i, w->items[i].item_render != NULL);

	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct svt_log *x, const struct svt_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SVT_LOG_MAX ? x->count : SVT_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct svt_entry *a = &x->entries[i];
		const struct svt_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(tick_fn expected, tick_fn actual, const struct svt_script *script)
{
	struct svt_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > SVT_LOG_MAX || logs[1].count > SVT_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_video_tick_probe(tick_fn actual, const struct svt_script *script)
{
	return compare(oracle_scene_video_tick, actual, script);
}

unsigned oracle_scene_video_tick_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_video_tick_mutant_probe(unsigned index, const struct svt_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_video_tick, mutant_tick, script);
	current_mutant = -1;
	return result;
}
