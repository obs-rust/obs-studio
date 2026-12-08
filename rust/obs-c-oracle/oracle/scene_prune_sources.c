/* Tier 3 (#5731): the verbatim extracted obs_scene_prune_sources() and the
 * real production adapter (libobs/obs-scenes-prune-fields.c.h, under its own
 * names, the one definition of each step in the oracle library), over a real
 * header scene. Both share recording stand-ins for the video mutex, the
 * scene's static update_transforms_and_prune_sources() and
 * obs_sceneitem_release(): each lock and unlock is logged with whether it was
 * the scene's video mutex and the lock depth after it, each walk with its
 * group item, size flag and lock depth, each release with the item and lock
 * depth. A scripted walk hands over chosen items (repeats allowed), and a
 * release can prune the same scene again. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define PRUNE_TLS __declspec(thread)
#else
#define PRUNE_TLS _Thread_local
#endif

#define PRUNE_ITEMS 8
#define PRUNE_PICKS 8
#define PRUNE_WALKS 2
#define PRUNE_LOG_MAX 64

typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

enum prune_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_WALK,
	OP_RELEASE,
};

struct prune_event {
	unsigned op;
	unsigned arg;
	int depth;
};

typedef void (*prune_fn)(obs_scene_t *scene);

struct prune_run {
	struct obs_scene scene;
	char slots[PRUNE_ITEMS];
	unsigned char picks[PRUNE_WALKS][PRUNE_PICKS];
	size_t pick_count[PRUNE_WALKS];
	unsigned walks;
	bool reenter;
	prune_fn prune;
	int depth;
	size_t count;
	struct prune_event log[PRUNE_LOG_MAX];
};

static PRUNE_TLS struct prune_run *current_run;

static void prune_log(unsigned op, unsigned arg)
{
	struct prune_run *run = current_run;
	if (run->count >= PRUNE_LOG_MAX)
		abort();
	run->log[run->count].op = op;
	run->log[run->count].arg = arg;
	run->log[run->count].depth = run->depth;
	run->count++;
}

static int prune_rec_lock(pthread_mutex_t *mutex)
{
	current_run->depth++;
	prune_log(OP_LOCK, mutex == &current_run->scene.video_mutex);
	return 0;
}

static int prune_rec_unlock(pthread_mutex_t *mutex)
{
	current_run->depth--;
	prune_log(OP_UNLOCK, mutex == &current_run->scene.video_mutex);
	return 0;
}

static void prune_rec_release(obs_sceneitem_t *item)
{
	struct prune_run *run = current_run;
	char *slot = (char *)item;
	unsigned index = PRUNE_ITEMS;
	if (slot >= run->slots && slot < run->slots + PRUNE_ITEMS)
		index = (unsigned)(slot - run->slots);
	prune_log(OP_RELEASE, index);
	if (run->reenter) {
		run->reenter = false;
		run->prune(&run->scene);
	}
}

/* The production adapter and the original, under their real names, on the
 * same stand-ins. The windows-gnu oracle build maps pthread_* to its own
 * names on the command line, so those go first. */
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock prune_rec_lock
#define pthread_mutex_unlock prune_rec_unlock
#define obs_sceneitem_release prune_rec_release
#include "scenes_prune_fields.inc"
#define obs_scene_prune_sources oracle_obs_scene_prune_sources
void obs_scene_prune_sources(obs_scene_t *scene);
#include "scenes-prune.inc"
#undef obs_scene_prune_sources
#undef obs_sceneitem_release
#undef pthread_mutex_unlock
#undef pthread_mutex_lock

static void update_transforms_and_prune_sources(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
						obs_sceneitem_t *group_sceneitem, bool scene_size_changed)
{
	struct prune_run *run = current_run;
	unsigned walk = run->walks++;
	prune_log(OP_WALK, (scene == &run->scene ? 1u : 0u) | (group_sceneitem ? 2u : 0u) |
				   (scene_size_changed ? 4u : 0u) | (remove_items->num ? 8u : 0u));
	if (walk >= PRUNE_WALKS)
		return;
	for (size_t i = 0; i < run->pick_count[walk]; i++)
		da_push_back(*remove_items, &(obs_sceneitem_t *){(obs_sceneitem_t *)&run->slots[run->picks[walk][i]]});
}

static void prune_original(obs_scene_t *scene)
{
	oracle_obs_scene_prune_sources(scene);
}

unsigned oracle_scene_prune_sources_probe(const unsigned char *first, size_t first_count, const unsigned char *second,
					  size_t second_count, bool reenter, prune_fn rust);

static void prune_setup(struct prune_run *run, const unsigned char *first, size_t first_count,
			const unsigned char *second, size_t second_count, bool reenter, prune_fn prune)
{
	memset(run, 0, sizeof(*run));
	run->pick_count[0] = first_count;
	run->pick_count[1] = second_count;
	for (size_t i = 0; i < first_count; i++)
		run->picks[0][i] = first[i];
	for (size_t i = 0; i < second_count; i++)
		run->picks[1][i] = second[i];
	run->reenter = reenter;
	run->prune = prune;
	current_run = run;
	prune(&run->scene);
	current_run = NULL;
}

/* first and second: the item indices (< 8, at most 8 each) the first and a
 * re-entered walk hand over. Returns 0 when both logs match, or the 1-based
 * index of the first differing entry. */
unsigned oracle_scene_prune_sources_probe(const unsigned char *first, size_t first_count, const unsigned char *second,
					  size_t second_count, bool reenter, prune_fn rust)
{
	if (first_count > PRUNE_PICKS || second_count > PRUNE_PICKS)
		abort();
	struct prune_run *expected = calloc(1, sizeof(*expected));
	struct prune_run *actual = calloc(1, sizeof(*actual));
	if (!expected || !actual)
		abort();
	prune_setup(expected, first, first_count, second, second_count, reenter, prune_original);
	prune_setup(actual, first, first_count, second, second_count, reenter, rust);
	unsigned result = 0;
	size_t count = expected->count > actual->count ? expected->count : actual->count;
	for (size_t i = 0; i < count && !result; i++) {
		if (i >= expected->count || i >= actual->count || expected->log[i].op != actual->log[i].op ||
		    expected->log[i].arg != actual->log[i].arg || expected->log[i].depth != actual->log[i].depth)
			result = (unsigned)i + 1;
	}
	if (!result && expected->count == 0)
		result = PRUNE_LOG_MAX + 1;
	free(expected);
	free(actual);
	return result;
}
