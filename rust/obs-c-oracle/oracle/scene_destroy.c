/* Tier 3: the unchanged scene_destroy() of libobs/obs-scenes-destroy.c.h
 * (#7353) as oracle_scene_destroy(), against the Rust export
 * obs_scene_destroy_run() called directly and through the static wrapper of
 * the production adapter (libobs/obs-scenes-destroy-fields.c.h, compiled
 * here). All run on the same real-layout scenes and through the same
 * recording stand-ins for remove_all_items() (which scene; it then destroys
 * the scenes the script nests in it, through the same entry, as the last
 * release of a nested scene or group does), pthread_mutex_destroy() (which
 * scene, which mutex) and bfree() (which scene). Each call is logged in
 * order with the scene's state at it: emptied, each mutex destroyed, freed.
 * Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SDESTROY_TLS __declspec(thread)
#else
#define SDESTROY_TLS _Thread_local
#endif

#define SDESTROY_SCENES 5
#define SDESTROY_LOG_MAX 64
#define SDESTROY_NONE 0xffu

enum sdestroy_op {
	OP_REMOVE_ALL = 1,
	OP_MUTEX,
	OP_FREE,
};

/* State bits of a scene. */
enum sdestroy_state {
	ST_EMPTIED = 1,
	ST_VIDEO = 2,
	ST_AUDIO = 4,
	ST_FREED = 8,
	ST_OTHER = 16,
};

/* `struct Script` of scene_destroy_parity.rs. */
struct sdestroy_script {
	/* Scenes 0..count; scene 0 is destroyed. */
	uint8_t count;
	/* parent[i]: the scene whose item holds scene i last, SDESTROY_NONE
	 * for none (and for scene 0). */
	uint8_t parent[SDESTROY_SCENES];
};

struct sdestroy_entry {
	int op;
	long long scene;
	long long what;
	long long state;
};

struct sdestroy_log {
	unsigned count;
	struct sdestroy_entry entries[SDESTROY_LOG_MAX];
};

typedef void (*destroy_fn)(void *data);

struct sdestroy_world {
	struct obs_scene scenes[SDESTROY_SCENES];
	unsigned state[SDESTROY_SCENES];
	const struct sdestroy_script *script;
	struct sdestroy_log *log;
	destroy_fn destroy;
};

static SDESTROY_TLS struct sdestroy_world *current;

static long long scene_index(const void *scene)
{
	for (long long i = 0; i < SDESTROY_SCENES; i++)
		if (scene == &current->scenes[i])
			return i;
	return scene ? -2 : -1;
}

static void record(int op, long long scene, long long what)
{
	struct sdestroy_log *log = current->log;
	if (log->count < SDESTROY_LOG_MAX) {
		log->entries[log->count].op = op;
		log->entries[log->count].scene = scene;
		log->entries[log->count].what = what;
		log->entries[log->count].state = scene >= 0 ? (long long)current->state[scene] : -1;
	}
	log->count++;
}

static void mark(long long scene, unsigned bit)
{
	if (scene >= 0)
		current->state[scene] |= bit;
}

/* remove_all_items(): logged, then each scene nested in this one is
 * destroyed through the entry under test, in index order. */
static void remove_all_items(struct obs_scene *scene)
{
	const long long index = scene_index(scene);
	record(OP_REMOVE_ALL, index, 0);
	mark(index, ST_EMPTIED);
	if (index < 0)
		return;
	for (unsigned i = 1; i < current->script->count && i < SDESTROY_SCENES; i++)
		if (current->script->parent[i] == index)
			current->destroy(&current->scenes[i]);
}

static int rec_mutex_destroy(pthread_mutex_t *mutex)
{
	long long index = -2;
	unsigned bit = ST_OTHER;
	for (long long i = 0; i < SDESTROY_SCENES; i++) {
		if (mutex == &current->scenes[i].video_mutex) {
			index = i;
			bit = ST_VIDEO;
		} else if (mutex == &current->scenes[i].audio_mutex) {
			index = i;
			bit = ST_AUDIO;
		}
	}
	record(OP_MUTEX, index, bit);
	mark(index, bit);
	return 0;
}

static void rec_bfree(void *ptr)
{
	const long long index = scene_index(ptr);
	record(OP_FREE, index, 0);
	mark(index, ST_FREED);
}

/* Keep any command-line pthread renames for the code after this. */
#pragma push_macro("pthread_mutex_destroy")
#undef pthread_mutex_destroy
#define pthread_mutex_destroy rec_mutex_destroy
#define bfree rec_bfree

/* The adapter; its own static wrapper is renamed so the original's keeps
 * its name. */
#define scene_destroy fields_scene_destroy
#include "libobs/obs-scenes-destroy-fields.c.h"
#undef scene_destroy

/* The original. */
#include "libobs/obs-scenes-destroy.c.h"

void oracle_scene_destroy(void *data);
void oracle_scene_destroy(void *data)
{
	scene_destroy(data);
}

void oracle_scene_destroy_fields(void *data);
void oracle_scene_destroy_fields(void *data)
{
	fields_scene_destroy(data);
}

/* Planted mutants of the original, each one change. */
enum mutant {
	M_NO_REMOVE,
	M_REMOVE_AFTER_MUTEXES,
	M_REMOVE_TWICE,
	M_AUDIO_FIRST,
	M_NO_VIDEO,
	M_NO_AUDIO,
	M_VIDEO_TWICE,
	M_FREE_FIRST,
	M_FREE_BEFORE_AUDIO,
	M_NO_FREE,
	M_COUNT,
};

static SDESTROY_TLS int current_mutant = -1;

#define MUT(m) (current_mutant == (m))

static void mutant_entry(void *data)
{
	struct obs_scene *scene = data;

	if (MUT(M_FREE_FIRST))
		bfree(scene);

	if (!MUT(M_NO_REMOVE) && !MUT(M_REMOVE_AFTER_MUTEXES))
		remove_all_items(scene);
	if (MUT(M_REMOVE_TWICE))
		remove_all_items(scene);

	if (MUT(M_AUDIO_FIRST)) {
		pthread_mutex_destroy(&scene->audio_mutex);
		pthread_mutex_destroy(&scene->video_mutex);
	} else {
		if (!MUT(M_NO_VIDEO))
			pthread_mutex_destroy(&scene->video_mutex);
		if (MUT(M_FREE_BEFORE_AUDIO))
			bfree(scene);
		if (MUT(M_VIDEO_TWICE))
			pthread_mutex_destroy(&scene->video_mutex);
		else if (!MUT(M_NO_AUDIO))
			pthread_mutex_destroy(&scene->audio_mutex);
	}

	if (MUT(M_REMOVE_AFTER_MUTEXES))
		remove_all_items(scene);

	if (!MUT(M_NO_FREE) && !MUT(M_FREE_FIRST) && !MUT(M_FREE_BEFORE_AUDIO))
		bfree(scene);
}

#undef MUT
#undef bfree
#undef pthread_mutex_destroy
#pragma pop_macro("pthread_mutex_destroy")

unsigned oracle_scene_destroy_probe(destroy_fn actual, const struct sdestroy_script *script);
unsigned oracle_scene_destroy_mutants(void);
unsigned oracle_scene_destroy_mutant_probe(unsigned index, const struct sdestroy_script *script);

static void run(struct sdestroy_log *log, destroy_fn destroy, const struct sdestroy_script *script)
{
	struct sdestroy_world *w = calloc(1, sizeof(*w));
	if (!w)
		abort();
	current = w;
	w->log = log;
	w->script = script;
	w->destroy = destroy;

	destroy(&w->scenes[0]);

	/* Every scene's final state, after the calls. */
	for (unsigned i = 0; i < SDESTROY_SCENES; i++)
		record(0, i, 0);

	current = NULL;
	free(w);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sdestroy_log *x, const struct sdestroy_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SDESTROY_LOG_MAX ? x->count : SDESTROY_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sdestroy_entry *a = &x->entries[i];
		const struct sdestroy_entry *b = &y->entries[i];
		if (a->op != b->op || a->scene != b->scene || a->what != b->what || a->state != b->state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(destroy_fn expected, destroy_fn actual, const struct sdestroy_script *script)
{
	struct sdestroy_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, script);
	run(&logs[1], actual, script);
	unsigned result = 0;
	if (logs[0].count > SDESTROY_LOG_MAX || logs[1].count > SDESTROY_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

/* The original against `actual` (the Rust export), and against the
 * adapter's static wrapper over it. */
unsigned oracle_scene_destroy_probe(destroy_fn actual, const struct sdestroy_script *script)
{
	return compare(oracle_scene_destroy, actual, script) |
	       compare(oracle_scene_destroy, oracle_scene_destroy_fields, script);
}

unsigned oracle_scene_destroy_mutants(void)
{
	return M_COUNT;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_scene_destroy_mutant_probe(unsigned index, const struct sdestroy_script *script)
{
	if (index >= M_COUNT)
		return 0;
	current_mutant = (int)index;
	unsigned result = compare(oracle_scene_destroy, mutant_entry, script);
	current_mutant = -1;
	return result;
}
