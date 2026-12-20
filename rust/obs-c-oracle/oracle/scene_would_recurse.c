/* Tier 3: the unchanged move_would_recurse() and contains_source_cb() of
 * libobs/obs-scenes-would-recurse.c.h (#7231) as
 * oracle_scene_would_recurse(), against the Rust export
 * obs_scene_would_recurse_run(). Both run on the same real-layout scene,
 * item and sources and through the same recording stand-in for
 * obs_source_enum_full_tree(), which walks a scripted tree of the sources
 * (depth first, a child's own children before it, as the real walk does)
 * and logs the root and every (parent, child) it hands the callback; the
 * export goes through the production adapter
 * (libobs/obs-scenes-would-recurse-fields.c.h, compiled here). The logs and
 * the answer are compared field by field. Planted mutants of the original
 * run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SWREC_TLS __declspec(thread)
#else
#define SWREC_TLS _Thread_local
#endif

#define SWREC_SOURCES 7
#define SWREC_KIDS 3
#define SWREC_LOG_MAX 128
#define SWREC_NONE 0xffu

enum swrec_op {
	OP_WALK = 1,
	OP_CHILD,
	OP_RESULT,
};

/* `struct Script` of scene_would_recurse_parity.rs. */
struct swrec_script {
	/* Each source's children, SWREC_NONE after the last; a child is always
	 * a later source, so the tree has no cycle. */
	uint8_t kids[SWREC_SOURCES][SWREC_KIDS];
	/* The scene's source and the item's source. */
	uint8_t to_source;
	uint8_t item_source;
};

struct swrec_entry {
	int op;
	long long a;
	long long b;
};

struct swrec_log {
	unsigned count;
	struct swrec_entry entries[SWREC_LOG_MAX];
};

struct swrec_world {
	struct obs_scene scene;
	struct obs_scene_item item;
	struct obs_source sources[SWREC_SOURCES];
	const struct swrec_script *script;
	struct swrec_log *log;
};

static SWREC_TLS struct swrec_world *current;

static void record(int op, long long a, long long b)
{
	struct swrec_log *log = current->log;
	if (log->count < SWREC_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].a = a;
		log->entries[log->count].b = b;
	}
	log->count++;
}

static long long source_index(const struct obs_source *source)
{
	for (long long k = 0; k < SWREC_SOURCES; k++)
		if (source == &current->sources[k])
			return k;
	return source ? -2 : -1;
}

static void walk(unsigned root, obs_source_enum_proc_t callback, void *param)
{
	for (unsigned i = 0; i < SWREC_KIDS; i++) {
		const unsigned kid = current->script->kids[root][i];
		if (kid >= SWREC_SOURCES)
			break;
		if (kid <= root)
			continue;
		walk(kid, callback, param);
		record(OP_CHILD, root, kid);
		callback(&current->sources[root], &current->sources[kid], param);
	}
}

static void rec_enum_full_tree(obs_source_t *root, obs_source_enum_proc_t callback, void *param)
{
	const long long k = source_index(root);
	record(OP_WALK, k, 0);
	if (k >= 0)
		walk((unsigned)k, callback, param);
}

#define obs_source_enum_full_tree rec_enum_full_tree

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define move_would_recurse fields_move_would_recurse
#include "libobs/obs-scenes-would-recurse-fields.c.h"
#undef move_would_recurse

/* The original. */
#include "libobs/obs-scenes-would-recurse.c.h"

bool oracle_scene_would_recurse(obs_scene_t *to, obs_sceneitem_t *item);
bool oracle_scene_would_recurse(obs_scene_t *to, obs_sceneitem_t *item)
{
	return move_would_recurse(to, item);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NO_IDENTITY,
	M_IDENTITY_FALSE,
	M_WALK_TARGET,
	M_MATCH_PARENT,
	M_LAST_WINS,
	M_NO_WALK,
	M_TARGET_ITEM,
	M_COUNT,
};

static SWREC_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_cb(obs_source_t *parent, obs_source_t *child, void *param)
{
	struct contains_source_info *info = param;
	obs_source_t *seen = MUT(M_MATCH_PARENT) ? parent : child;
	if (MUT(M_LAST_WINS))
		info->found = seen == info->target;
	else if (seen == info->target)
		info->found = true;
}

static bool mutant_entry(obs_scene_t *to, obs_sceneitem_t *item)
{
	if (!MUT(M_NO_IDENTITY) && item->source == to->source)
		return !MUT(M_IDENTITY_FALSE);
	if (MUT(M_NO_WALK))
		return false;

	struct contains_source_info info = {MUT(M_TARGET_ITEM) ? item->source : to->source, false};
	obs_source_enum_full_tree(MUT(M_WALK_TARGET) ? to->source : item->source, mutant_cb, &info);
	return info.found;
}

#undef MUT
#undef obs_source_enum_full_tree

typedef bool (*check_fn)(obs_scene_t *to, obs_sceneitem_t *item);

unsigned oracle_scene_would_recurse_probe(check_fn actual, const struct swrec_script *script);
unsigned oracle_scene_would_recurse_mutants(void);
unsigned oracle_scene_would_recurse_mutant_probe(unsigned index, const struct swrec_script *script);

static void run(struct swrec_log *log, check_fn check, const struct swrec_script *script)
{
	struct swrec_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	w->log = log;
	w->script = script;
	w->scene.source = script->to_source < SWREC_SOURCES ? &w->sources[script->to_source] : NULL;
	w->item.source = script->item_source < SWREC_SOURCES ? &w->sources[script->item_source] : NULL;
	w->item.parent = &w->scene;
	current = w;
	bool result = check(&w->scene, &w->item);
	record(OP_RESULT, result, 0);
	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct swrec_log *x, const struct swrec_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SWREC_LOG_MAX ? x->count : SWREC_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct swrec_entry *a = &x->entries[i];
		const struct swrec_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(check_fn expected, check_fn actual, const struct swrec_script *script)
{
	struct swrec_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();

	run(&logs[0], expected, script);
	run(&logs[1], actual, script);

	unsigned result = 0;
	if (logs[0].count > SWREC_LOG_MAX || logs[1].count > SWREC_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against the Rust export. */
unsigned oracle_scene_would_recurse_probe(check_fn actual, const struct swrec_script *script)
{
	return compare(oracle_scene_would_recurse, actual, script);
}

unsigned oracle_scene_would_recurse_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_would_recurse_mutant_probe(unsigned index, const struct swrec_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_would_recurse, mutant_entry, script);
	current_mutant = -1;
	return result;
}
