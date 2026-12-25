/* Lifecycle stress test (#7685): several threads create, rename, look up,
 * show, rearrange and release libobs objects at the same time, while the
 * graphics thread ticks and renders them.
 *
 * Only the public API is used, so moving a private field cannot break the
 * test, and only as a host may use it: every call holds its own reference on
 * the objects it passes, and a filter is added to one source only, once.
 *
 * What fails the test, besides a crash, a hang or a sanitizer report:
 * - a lookup that returns a source with no reference left (#6486);
 * - a callback of an object whose destroy already ran;
 * - two shows, hides, activations or deactivations of one object in a row: the
 *   video tick must step each filter once per change (#6497);
 * - an object that is still alive when every reference is gone;
 * - an error in the libobs log ("Double destroy just occurred").
 *
 * Each scenario runs in a child process. The operation log is in memory the
 * parent shares, so it can be printed after any kind of failure. The seed
 * decides what each thread does, not how the threads interleave: a failing
 * seed is a place to start, and more runs of it may be needed.
 *
 *   OBS_STRESS_SEED=N  first seed (default 1)
 *   OBS_STRESS_RUNS=N  seeds to run per scenario
 *   OBS_STRESS_OPS=N   operations per thread and seed
 *   OBS_STRESS_KNOWN_BUG=N  also do what reaches the bug of issue N (see enum
 *                      known_bug and enum c_reference_bug), or all with "all"
 *
 * The core runs video on libobs-opengl, so the test is built on Linux only
 * and needs a display (xvfb-run); without one obs_startup() fails and the
 * scenarios skip. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE /* dladdr() */
#endif
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <errno.h>
#include <poll.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/wait.h>
#include <unistd.h>

#include <obs.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/threading.h>

#if defined(__SANITIZE_ADDRESS__) || defined(__SANITIZE_THREAD__)
#define DEFAULT_RUNS 16
#define HANG_SECONDS 200
#else
#define DEFAULT_RUNS 12
#define HANG_SECONDS 60
#endif
#define DEFAULT_OPS 400

#define WORKERS 4
#define SOURCES 6
#define MAX_FILTERS 6
#define HELD_SHOWS 3
#define NAMES 8
#define CHANNELS 3
#define SCENES 3
#define MAX_ITEMS 6
#define CANVASES 2

#define INPUT_ID "stress_input"
#define FILTER_ID "stress_filter"

/* Relaxed on purpose: a stronger order would tell TSan that threads are
 * synchronized where libobs does not synchronize them. */
#define relaxed_load(ptr) __atomic_load_n(ptr, __ATOMIC_RELAXED)
#define relaxed_inc(ptr) __atomic_add_fetch(ptr, 1, __ATOMIC_RELAXED)
#define relaxed_swap(ptr, val) __atomic_exchange_n(ptr, val, __ATOMIC_RELAXED)

/* ------------------------------------------------------------------------- */
/* Open libobs bugs this test found, by issue number. The operations that
 * reach one are left out or serialized by default, so that the default run
 * can find new ones. The fix of a bug removes its entry and that exception. */

enum known_bug {
	/* a filter after the first is freed while it is rendered */
	BUG_FILTER_FREED_IN_RENDER = 7736,
	/* a source renamed while one of its scene items is destroyed */
	BUG_RENAME_FREED_ITEM_HOTKEYS = 7741,
	/* insert_group in a canvas that loses its last reference: the group's
	 * list holds the group itself for a moment, and is walked then */
	BUG_INSERT_GROUP_FREED_CANVAS = 7925,
};

/* Bugs this test found that are fixed in the Rust code only. The default run
 * does what reaches them, except against libobs-c-reference, the original C,
 * which still has them. */
enum c_reference_bug {
	/* ungroup of a group that holds a removed source: NULL dereference */
	BUG_UNGROUP_REMOVED_SOURCE = 7737,
	/* a scene item removed by two threads, each with a reference */
	BUG_ITEM_REMOVED_TWICE = 7738,
	/* insert_group with an item that is removed at the same time */
	BUG_INSERT_GROUP_REMOVED_ITEM = 7739,
	/* a scene item removed before obs_scene_add() finished it */
	BUG_ITEM_REMOVED_IN_ADD = 7740,
	/* a source in a canvas renamed while it leaves the canvas */
	BUG_RENAME_LEAVING_CANVAS = 7742,
	/* a scene's size read while the scene leaves its canvas */
	BUG_SCENE_SIZE_LEAVING_CANVAS = 7743,
	/* a source destroyed while its canvas is */
	BUG_CANVAS_SOURCE_DESTROYED = 7744,
};

/* Set by main(), before there are other threads. */
static bool c_reference;

/* Tier 2 runs the C reference from its own directory with LD_LIBRARY_PATH. */
static bool loaded_c_reference(void)
{
	Dl_info info;
	if (!dladdr((void *)obs_startup, &info) || !info.dli_fname)
		return false;
	return strstr(info.dli_fname, "libobs-c-reference") != NULL;
}

static bool wanted_bug(int issue)
{
	const char *wanted = getenv("OBS_STRESS_KNOWN_BUG");
	return wanted && (strcmp(wanted, "all") == 0 || atoi(wanted) == issue);
}

static bool known_bug(enum known_bug issue)
{
	return wanted_bug((int)issue);
}

/* Whether to do what reaches the bug in the C reference. */
static bool past_c_bug(enum c_reference_bug issue)
{
	return !c_reference || wanted_bug((int)issue);
}

/* ------------------------------------------------------------------------- */
/* The operation log, shared with the parent process */

#define LOG_RING 64

enum child_exit {
	CHILD_OK = 0,
	CHILD_FAILED = 90,
	CHILD_NO_DISPLAY = 91,
};

struct log_entry {
	uint64_t seq;
	const char *op;
	int slot;
	int arg;
	bool done;
};

struct shared_log {
	uint64_t seed;
	uint64_t seq;
	int failed;
	char message[256];
	uint64_t used[WORKERS + 1];
	struct log_entry ring[WORKERS + 1][LOG_RING];
};

/* The last row belongs to the scenario's own thread. */
#define MAIN_ROW WORKERS

static struct shared_log *shared;

struct worker {
	int id;
	uint64_t rng;
	obs_source_t *shown[HELD_SHOWS];
	struct log_entry *entry;
};

static void log_begin(struct worker *w, const char *op)
{
	struct log_entry *e = &shared->ring[w->id][shared->used[w->id]++ % LOG_RING];
	e->seq = relaxed_inc(&shared->seq);
	e->op = op;
	e->slot = -1;
	e->arg = -1;
	e->done = false;
	w->entry = e;
}

/* The first failure wins; the parent prints it. */
static void stress_fail(const char *format, ...)
{
	if (!__atomic_exchange_n(&shared->failed, 1, __ATOMIC_ACQ_REL)) {
		va_list args;
		va_start(args, format);
		vsnprintf(shared->message, sizeof(shared->message), format, args);
		va_end(args);
		_exit(CHILD_FAILED);
	}
	/* Another thread is ending the process with its own message. */
	for (;;)
		pause();
}

static void print_log(void)
{
	uint64_t next[WORKERS + 1];
	for (int row = 0; row <= WORKERS; row++)
		next[row] = shared->used[row] > LOG_RING ? shared->used[row] - LOG_RING : 0;

	fprintf(stderr, "last operations, oldest first (order, thread, operation, slot, argument):\n");
	for (;;) {
		int first = -1;
		for (int row = 0; row <= WORKERS; row++) {
			if (next[row] == shared->used[row])
				continue;
			if (first < 0 || shared->ring[row][next[row] % LOG_RING].seq <
						 shared->ring[first][next[first] % LOG_RING].seq)
				first = row;
		}
		if (first < 0)
			break;
		const struct log_entry *e = &shared->ring[first][next[first]++ % LOG_RING];
		fprintf(stderr, "  %8llu  %s%d  %-16s %3d %3d%s\n", (unsigned long long)e->seq,
			first == MAIN_ROW ? "main " : "worker ", first, e->op, e->slot, e->arg,
			e->done ? "" : "  <- not finished");
	}
}

/* ------------------------------------------------------------------------- */
/* Random numbers (splitmix64) and jitter */

static uint64_t rnd(struct worker *w)
{
	uint64_t z = (w->rng += 0x9e3779b97f4a7c15ULL);
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
	z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
	return z ^ (z >> 31);
}

static int pick(struct worker *w, int count)
{
	return (int)(rnd(w) % (uint64_t)count);
}

static int pick_slot(struct worker *w, int count)
{
	return w->entry->slot = pick(w, count);
}

static int pick_arg(struct worker *w, int count)
{
	return w->entry->arg = pick(w, count);
}

/* Lets another thread in while libobs is in the middle of something. It only
 * widens windows: nothing waits for it. */
static void jitter(void)
{
	static unsigned int calls;
	for (unsigned int n = relaxed_inc(&calls) * 2654435761u >> 29; n > 0; n--)
		sched_yield();
}

/* ------------------------------------------------------------------------- */
/* The objects' own data: never freed before the process ends, so a late
 * callback is reported and does not read freed memory of the test */

enum { STEP_NONE, STEP_ON, STEP_OFF };

struct instance {
	const char *kind;
	int destroyed;
	int shown;
	int active;
	obs_source_t *source;
	struct instance *next;
};

static pthread_mutex_t instances_mutex = PTHREAD_MUTEX_INITIALIZER;
static struct instance *instances;
static long live_instances;
static os_event_t *instance_gone;

static struct instance *instance_create(const char *kind)
{
	struct instance *inst = calloc(1, sizeof(*inst));
	if (!inst)
		abort();
	inst->kind = kind;
	pthread_mutex_lock(&instances_mutex);
	inst->next = instances;
	instances = inst;
	live_instances++;
	pthread_mutex_unlock(&instances_mutex);
	return inst;
}

static void instance_destroy(void *data)
{
	struct instance *inst = data;
	if (relaxed_swap(&inst->destroyed, 1))
		stress_fail("a %s was destroyed twice", inst->kind);
	pthread_mutex_lock(&instances_mutex);
	live_instances--;
	pthread_mutex_unlock(&instances_mutex);
	os_event_signal(instance_gone);
}

static long instances_alive(void)
{
	pthread_mutex_lock(&instances_mutex);
	long alive = live_instances;
	pthread_mutex_unlock(&instances_mutex);
	return alive;
}

static void check_alive(const struct instance *inst, const char *callback)
{
	if (relaxed_load(&inst->destroyed))
		stress_fail("the %s callback of a %s ran after its destroy", callback, inst->kind);
}

static void step(struct instance *inst, int *state, int to, const char *callback)
{
	check_alive(inst, callback);
	if (relaxed_swap(state, to) == to)
		stress_fail("a %s got its %s callback twice in a row", inst->kind, callback);
	jitter();
	check_alive(inst, callback);
}

static void instance_show(void *data)
{
	struct instance *inst = data;
	step(inst, &inst->shown, STEP_ON, "show");
}

static void instance_hide(void *data)
{
	struct instance *inst = data;
	step(inst, &inst->shown, STEP_OFF, "hide");
}

static void instance_activate(void *data)
{
	struct instance *inst = data;
	step(inst, &inst->active, STEP_ON, "activate");
}

static void instance_deactivate(void *data)
{
	struct instance *inst = data;
	step(inst, &inst->active, STEP_OFF, "deactivate");
}

static void instance_tick(void *data, float seconds)
{
	UNUSED_PARAMETER(seconds);
	check_alive(data, "video_tick");
}

/* ------------------------------------------------------------------------- */
/* The input and the filter */

static const char *stress_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "lifecycle stress";
}

static void *input_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	struct instance *inst = instance_create("source");
	inst->source = source;
	return inst;
}

static void *filter_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	struct instance *inst = instance_create("filter");
	inst->source = source;
	return inst;
}

static uint32_t input_size(void *data)
{
	UNUSED_PARAMETER(data);
	return 16;
}

static void input_render(void *data, gs_effect_t *effect)
{
	UNUSED_PARAMETER(effect);
	check_alive(data, "video_render");
	jitter();
}

static void filter_render(void *data, gs_effect_t *effect)
{
	UNUSED_PARAMETER(effect);
	struct instance *inst = data;
	check_alive(inst, "video_render");
	jitter();
	if (obs_source_process_filter_begin(inst->source, GS_RGBA, OBS_ALLOW_DIRECT_RENDERING))
		obs_source_process_filter_end(inst->source, obs_get_base_effect(OBS_EFFECT_DEFAULT), 0, 0);
}

/* libobs runs this between taking the filter off the list and dropping its
 * reference, also from inside the destroy of the source. */
static void filter_removed(void *data, obs_source_t *source)
{
	UNUSED_PARAMETER(source);
	check_alive(data, "filter_remove");
	jitter();
}

static struct obs_source_info input_info = {
	.id = INPUT_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_AUDIO,
	.get_name = stress_name,
	.create = input_create,
	.destroy = instance_destroy,
	.get_width = input_size,
	.get_height = input_size,
	.show = instance_show,
	.hide = instance_hide,
	.activate = instance_activate,
	.deactivate = instance_deactivate,
	.video_tick = instance_tick,
	.video_render = input_render,
};

static struct obs_source_info filter_info = {
	.id = FILTER_ID,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = stress_name,
	.create = filter_create,
	.destroy = instance_destroy,
	.show = instance_show,
	.hide = instance_hide,
	.activate = instance_activate,
	.deactivate = instance_deactivate,
	.video_tick = instance_tick,
	.video_render = filter_render,
	.filter_remove = filter_removed,
};

/* ------------------------------------------------------------------------- */
/* The tables of objects the workers share. Each slot owns one reference;
 * the lock covers the slot only, never a libobs operation under test. */

static pthread_mutex_t table_mutex = PTHREAD_MUTEX_INITIALIZER;
static struct {
	obs_source_t *source;
	char uuid[64];
} sources[SOURCES];

static const char *random_name(struct worker *w)
{
	static const char *names[NAMES] = {"stress a", "stress b", "stress c", "stress d",
					   "stress e", "stress f", "stress g", "stress h"};
	return names[pick_arg(w, NAMES)];
}

/* A new reference on a slot's source, or NULL when the slot is empty. */
static obs_source_t *take_source(int slot)
{
	pthread_mutex_lock(&table_mutex);
	obs_source_t *source = obs_source_get_ref(sources[slot].source);
	bool lost = sources[slot].source && !source;
	pthread_mutex_unlock(&table_mutex);
	if (lost)
		stress_fail("the source of slot %d lost the reference the test holds", slot);
	return source;
}

/* Gives the slot the caller's reference on source (NULL empties it). */
static void put_source(int slot, obs_source_t *source)
{
	pthread_mutex_lock(&table_mutex);
	obs_source_t *old = sources[slot].source;
	sources[slot].source = source;
	snprintf(sources[slot].uuid, sizeof(sources[slot].uuid), "%s", source ? obs_source_get_uuid(source) : "");
	pthread_mutex_unlock(&table_mutex);
	obs_source_release(old);
}

/* A source from a lookup comes with a reference, so taking one more works. */
static void check_found(obs_source_t *source, const char *lookup)
{
	if (!source)
		return;
	jitter();
	obs_source_t *again = obs_source_get_ref(source);
	if (!again)
		stress_fail("%s returned a source with no reference left", lookup);
	obs_source_release(again);
	obs_source_release(source);
}

/* ------------------------------------------------------------------------- */
/* Operations on sources */

static void op_source_create(struct worker *w)
{
	int slot = pick_slot(w, SOURCES);
	obs_source_t *source = obs_source_create(INPUT_ID, random_name(w), NULL, NULL);
	if (!source)
		stress_fail("obs_source_create failed");
	put_source(slot, source);
}

static void op_source_release(struct worker *w)
{
	put_source(pick_slot(w, SOURCES), NULL);
}

static void op_source_remove(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	obs_source_remove(source);
	obs_source_release(source);
}

static void op_source_rename(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	if (source)
		obs_source_set_name(source, random_name(w));
	obs_source_release(source);
}

static void op_source_by_name(struct worker *w)
{
	check_found(obs_get_source_by_name(random_name(w)), "obs_get_source_by_name");
}

static void op_source_by_uuid(struct worker *w)
{
	char uuid[sizeof(sources[0].uuid)];
	int slot = pick_slot(w, SOURCES);
	pthread_mutex_lock(&table_mutex);
	memcpy(uuid, sources[slot].uuid, sizeof(uuid));
	pthread_mutex_unlock(&table_mutex);
	if (!*uuid)
		return;
	/* Again and again while another worker can release it. */
	for (int i = 0; i < 8; i++)
		check_found(obs_get_source_by_uuid(uuid), "obs_get_source_by_uuid");
}

/* A weak reference gives a usable source or none. */
static void op_source_weak(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	obs_weak_source_t *weak = obs_source_get_weak_source(source);
	obs_source_release(source);
	jitter();
	check_found(obs_weak_source_get_source(weak), "obs_weak_source_get_source");
	obs_weak_source_release(weak);
}

struct enum_pick {
	int left;
	obs_source_t *source;
};

/* Both enumerations may show a source that is being destroyed; taking a
 * reference is how a callback finds out. */
static bool pick_enumerated(void *param, obs_source_t *source)
{
	struct enum_pick *p = param;
	if (p->left-- > 0)
		return true;
	p->source = obs_source_get_ref(source);
	return p->source == NULL;
}

static void op_source_enum(struct worker *w)
{
	struct enum_pick p = {.left = pick_arg(w, SOURCES)};
	if (pick(w, 2))
		obs_enum_sources(pick_enumerated, &p);
	else
		obs_enum_all_sources(pick_enumerated, &p);
	check_found(p.source, "a source enumeration");
}

/* Shows a source, or hides one this worker showed before. */
static void op_source_show(struct worker *w)
{
	int held = pick_arg(w, HELD_SHOWS);
	if (w->shown[held]) {
		obs_source_dec_showing(w->shown[held]);
		obs_source_release(w->shown[held]);
		w->shown[held] = NULL;
		return;
	}
	w->shown[held] = take_source(pick_slot(w, SOURCES));
	if (w->shown[held])
		obs_source_inc_showing(w->shown[held]);
}

static void op_source_channel(struct worker *w)
{
	obs_source_t *source = pick(w, 4) ? take_source(pick_slot(w, SOURCES)) : NULL;
	obs_set_output_source((uint32_t)pick_arg(w, CHANNELS), source);
	obs_source_release(source);
}

static void render_task(void *param)
{
	obs_source_t *source = param;
	gs_texrender_t *texrender = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	if (gs_texrender_begin(texrender, 16, 16)) {
		gs_ortho(0.0f, 16.0f, 0.0f, 16.0f, -100.0f, 100.0f);
		obs_source_video_render(source);
		gs_texrender_end(texrender);
	}
	gs_texrender_destroy(texrender);
	obs_source_release(source);
}

/* Renders on the graphics thread, as a preview or a screenshot does. */
static void op_source_render(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	if (source)
		obs_queue_task(OBS_TASK_GRAPHICS, render_task, source, pick(w, 4) == 0);
}

/* ------------------------------------------------------------------------- */
/* Operations on a source's filters */

static void pick_filter_cb(obs_source_t *parent, obs_source_t *filter, void *param)
{
	UNUSED_PARAMETER(parent);
	struct enum_pick *p = param;
	if (p->left-- == 0)
		p->source = obs_source_get_ref(filter);
}

/* A new reference on one of the source's filters, or NULL. */
static obs_source_t *take_filter(struct worker *w, obs_source_t *source)
{
	struct enum_pick p = {.left = pick_arg(w, MAX_FILTERS)};
	if (source)
		obs_source_enum_filters(source, pick_filter_cb, &p);
	return p.source;
}

static void op_filter_add(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	if (source && obs_source_filter_count(source) < MAX_FILTERS) {
		const char *name = random_name(w);
		obs_source_t *filter = pick(w, 2) ? obs_source_create_private(FILTER_ID, name, NULL)
						  : obs_source_create(FILTER_ID, name, NULL, NULL);
		if (!filter)
			stress_fail("creating a filter failed");
		obs_source_filter_add(source, filter);
		obs_source_release(filter);
	}
	obs_source_release(source);
}

struct filter_removal {
	obs_source_t *source;
	obs_source_t *filter;
};

static void filter_remove_task(void *param)
{
	struct filter_removal *removal = param;
	obs_source_filter_remove(removal->source, removal->filter);
	obs_source_release(removal->filter);
	obs_source_release(removal->source);
	free(removal);
}

/* On the graphics thread, so between two renders. The other threads still run
 * against the removal. */
static void op_filter_remove(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	obs_source_t *filter = take_filter(w, source);
	if (!filter) {
		obs_source_release(source);
		return;
	}
	struct filter_removal *removal = malloc(sizeof(*removal));
	if (!removal)
		abort();
	*removal = (struct filter_removal){source, filter};
	if (known_bug(BUG_FILTER_FREED_IN_RENDER))
		filter_remove_task(removal);
	else
		obs_queue_task(OBS_TASK_GRAPHICS, filter_remove_task, removal, pick(w, 4) == 0);
}

static void op_filter_reorder(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	obs_source_t *filter = take_filter(w, source);
	if (filter && pick(w, 2))
		obs_source_filter_set_order(source, filter, (enum obs_order_movement)pick(w, 4));
	else if (filter)
		obs_source_filter_set_index(source, filter, (size_t)pick(w, MAX_FILTERS));
	obs_source_release(filter);
	obs_source_release(source);
}

static void op_filter_rename(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	obs_source_t *filter = take_filter(w, source);
	if (filter)
		obs_source_set_name(filter, random_name(w));
	obs_source_release(filter);
	obs_source_release(source);
}

static void op_filter_by_name(struct worker *w)
{
	obs_source_t *source = take_source(pick_slot(w, SOURCES));
	if (source)
		check_found(obs_source_get_filter_by_name(source, random_name(w)), "obs_source_get_filter_by_name");
	obs_source_release(source);
}

static void op_filter_copy(struct worker *w)
{
	obs_source_t *from = take_source(pick_slot(w, SOURCES));
	obs_source_t *to = take_source(pick(w, SOURCES));
	if (from && to && obs_source_filter_count(to) < 2)
		obs_source_copy_filters(to, from);
	obs_source_release(to);
	obs_source_release(from);
}

/* ------------------------------------------------------------------------- */
/* Operations on scenes, scene items and groups
 *
 * `edit` serializes the changes to the items of one scene, because of the
 * known bugs above. Everything else (the tick, the lookups, the other scenes
 * with the same sources) runs against the edits. */

static struct {
	obs_scene_t *scene;
	pthread_mutex_t edit;
} scenes[SCENES];

static obs_canvas_t *canvases[CANVASES];

static void lock_edit(int slot, enum c_reference_bug issue)
{
	if (!past_c_bug(issue))
		pthread_mutex_lock(&scenes[slot].edit);
}

static void unlock_edit(int slot, enum c_reference_bug issue)
{
	if (!past_c_bug(issue))
		pthread_mutex_unlock(&scenes[slot].edit);
}

static obs_scene_t *take_scene(int slot)
{
	pthread_mutex_lock(&table_mutex);
	obs_scene_t *scene = obs_scene_get_ref(scenes[slot].scene);
	bool lost = scenes[slot].scene && !scene;
	pthread_mutex_unlock(&table_mutex);
	if (lost)
		stress_fail("the scene of slot %d lost the reference the test holds", slot);
	return scene;
}

static void scene_remove_task(void *param)
{
	obs_source_remove(param);
}

/* The canvas of a scene holds a reference too, until the scene is removed.
 * With the C reference the removal runs between two renders and between two
 * edits of the scene. */
static void put_scene(int slot, obs_scene_t *scene)
{
	pthread_mutex_lock(&table_mutex);
	obs_scene_t *old = scenes[slot].scene;
	scenes[slot].scene = scene;
	pthread_mutex_unlock(&table_mutex);
	if (old && past_c_bug(BUG_SCENE_SIZE_LEAVING_CANVAS)) {
		obs_source_remove(obs_scene_get_source(old));
	} else if (old) {
		pthread_mutex_lock(&scenes[slot].edit);
		obs_queue_task(OBS_TASK_GRAPHICS, scene_remove_task, obs_scene_get_source(old), true);
		pthread_mutex_unlock(&scenes[slot].edit);
	}
	obs_scene_release(old);
}

static obs_canvas_t *take_canvas(int slot)
{
	pthread_mutex_lock(&table_mutex);
	obs_canvas_t *canvas = canvases[slot] ? obs_canvas_get_ref(canvases[slot]) : NULL;
	bool lost = canvases[slot] && !canvas;
	pthread_mutex_unlock(&table_mutex);
	if (lost)
		stress_fail("the canvas of slot %d lost the reference the test holds", slot);
	return canvas;
}

static void put_canvas(int slot, obs_canvas_t *canvas)
{
	pthread_mutex_lock(&table_mutex);
	obs_canvas_t *old = canvases[slot];
	canvases[slot] = canvas;
	pthread_mutex_unlock(&table_mutex);
	if (old) {
		obs_canvas_remove(old);
		obs_canvas_release(old);
	}
}

static void op_scene_create(struct worker *w)
{
	int slot = pick_slot(w, SCENES);
	obs_canvas_t *canvas = pick(w, 3) == 0 ? take_canvas(pick(w, CANVASES)) : NULL;
	const char *name = random_name(w);
	obs_scene_t *scene = canvas ? obs_canvas_scene_create(canvas, name) : obs_scene_create(name);
	if (!scene)
		stress_fail("creating a scene failed");
	if (canvas)
		obs_canvas_release(canvas);
	put_scene(slot, scene);
}

static void op_scene_release(struct worker *w)
{
	put_scene(pick_slot(w, SCENES), NULL);
}

static void op_scene_rename(struct worker *w)
{
	obs_scene_t *scene = take_scene(pick_slot(w, SCENES));
	if (scene)
		obs_source_set_name(obs_scene_get_source(scene), random_name(w));
	obs_scene_release(scene);
}

static void op_scene_enum(struct worker *w)
{
	struct enum_pick p = {.left = pick_arg(w, SCENES)};
	obs_enum_scenes(pick_enumerated, &p);
	check_found(p.source, "obs_enum_scenes");
}

static void op_scene_channel(struct worker *w)
{
	obs_scene_t *scene = take_scene(pick_slot(w, SCENES));
	if (scene)
		obs_set_output_source((uint32_t)pick_arg(w, CHANNELS), obs_scene_get_source(scene));
	obs_scene_release(scene);
}

static bool count_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	UNUSED_PARAMETER(scene);
	UNUSED_PARAMETER(item);
	++*(int *)param;
	return true;
}

static void add_locked(void *param, obs_scene_t *scene)
{
	obs_scene_add(scene, param);
}

static void op_item_add(struct worker *w)
{
	int slot = pick_slot(w, SCENES);
	obs_scene_t *scene = take_scene(slot);
	obs_source_t *source = take_source(pick_arg(w, SOURCES));
	int count = 0;
	lock_edit(slot, BUG_ITEM_REMOVED_IN_ADD);
	obs_scene_enum_items(scene, count_item, &count);
	if (scene && source && count < MAX_ITEMS) {
		if (pick(w, 2))
			obs_scene_atomic_update(scene, add_locked, source);
		else
			obs_scene_add(scene, source);
	}
	unlock_edit(slot, BUG_ITEM_REMOVED_IN_ADD);
	obs_source_release(source);
	obs_scene_release(scene);
}

enum item_kind { ITEM_ANY, ITEM_GROUP, ITEM_PLAIN };

struct item_pick {
	enum item_kind kind;
	int left;
	obs_sceneitem_t *item;
};

static bool pick_item_cb(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	UNUSED_PARAMETER(scene);
	struct item_pick *p = param;
	if (p->kind != ITEM_ANY && obs_sceneitem_is_group(item) != (p->kind == ITEM_GROUP))
		return true;
	if (p->left-- > 0)
		return true;
	obs_sceneitem_addref(item);
	p->item = item;
	return false;
}

/* A new reference on one of the scene's items, or NULL. */
static obs_sceneitem_t *take_item(struct worker *w, obs_scene_t *scene, enum item_kind kind)
{
	struct item_pick p = {.kind = kind, .left = pick(w, kind == ITEM_GROUP ? 2 : MAX_ITEMS)};
	obs_scene_enum_items(scene, pick_item_cb, &p);
	return p.item;
}

static void op_item_visible(struct worker *w)
{
	int slot = pick_slot(w, SCENES);
	pthread_mutex_lock(&scenes[slot].edit);
	obs_scene_t *scene = take_scene(slot);
	obs_sceneitem_t *item = take_item(w, scene, ITEM_ANY);
	if (item)
		obs_sceneitem_set_visible(item, !obs_sceneitem_visible(item));
	obs_sceneitem_release(item);
	obs_scene_release(scene);
	pthread_mutex_unlock(&scenes[slot].edit);
}

static void op_item_order(struct worker *w)
{
	int slot = pick_slot(w, SCENES);
	pthread_mutex_lock(&scenes[slot].edit);
	obs_scene_t *scene = take_scene(slot);
	obs_sceneitem_t *item = take_item(w, scene, ITEM_ANY);
	if (item)
		obs_sceneitem_set_order(item, (enum obs_order_movement)pick_arg(w, 4));
	obs_sceneitem_release(item);
	obs_scene_release(scene);
	pthread_mutex_unlock(&scenes[slot].edit);
}

static void op_item_remove(struct worker *w)
{
	int slot = pick_slot(w, SCENES);
	lock_edit(slot, BUG_ITEM_REMOVED_TWICE);
	obs_scene_t *scene = take_scene(slot);
	obs_sceneitem_t *item = take_item(w, scene, ITEM_ANY);
	obs_sceneitem_remove(item);
	obs_sceneitem_release(item);
	obs_scene_release(scene);
	unlock_edit(slot, BUG_ITEM_REMOVED_TWICE);
}

/* Groups are made in the main canvas only, which lives as long as libobs. */
static bool in_main_canvas(obs_scene_t *scene)
{
	obs_canvas_t *canvas = scene ? obs_source_get_canvas(obs_scene_get_source(scene)) : NULL;
	if (!canvas)
		return false;
	bool is_main = (obs_canvas_get_flags(canvas) & MAIN) != 0;
	obs_canvas_release(canvas);
	return is_main;
}

static void op_group(struct worker *w)
{
	int slot = pick_slot(w, SCENES);
	lock_edit(slot, BUG_INSERT_GROUP_REMOVED_ITEM);
	obs_scene_t *scene = take_scene(slot);
	bool can_group = known_bug(BUG_INSERT_GROUP_FREED_CANVAS) || in_main_canvas(scene);
	obs_sceneitem_t *item = can_group ? take_item(w, scene, ITEM_PLAIN) : NULL;
	if (item)
		obs_scene_insert_group(scene, random_name(w), &item, 1);
	obs_sceneitem_release(item);
	obs_scene_release(scene);
	unlock_edit(slot, BUG_INSERT_GROUP_REMOVED_ITEM);
}

static void op_ungroup(struct worker *w)
{
	int slot = pick_slot(w, SCENES);
	pthread_mutex_lock(&scenes[slot].edit);
	obs_scene_t *scene = take_scene(slot);
	obs_sceneitem_t *group = take_item(w, scene, ITEM_GROUP);
	obs_sceneitem_group_ungroup(group);
	obs_sceneitem_release(group);
	obs_scene_release(scene);
	pthread_mutex_unlock(&scenes[slot].edit);
}

/* Moves an item into a group of its scene, or out of one. */
static void op_group_move(struct worker *w)
{
	int slot = pick_slot(w, SCENES);
	pthread_mutex_lock(&scenes[slot].edit);
	obs_scene_t *scene = take_scene(slot);
	obs_sceneitem_t *group = take_item(w, scene, ITEM_GROUP);
	bool into = pick_arg(w, 2) != 0;
	obs_sceneitem_t *item = NULL;
	if (group && into) {
		item = take_item(w, scene, ITEM_PLAIN);
		obs_sceneitem_group_add_item(group, item);
	} else if (group) {
		struct item_pick p = {.kind = ITEM_ANY, .left = 0};
		obs_sceneitem_group_enum_items(group, pick_item_cb, &p);
		item = p.item;
		obs_sceneitem_group_remove_item(group, item);
	}
	obs_sceneitem_release(item);
	obs_sceneitem_release(group);
	obs_scene_release(scene);
	pthread_mutex_unlock(&scenes[slot].edit);
}

/* ------------------------------------------------------------------------- */
/* Operations on canvases */

static struct obs_video_info video_info(uint32_t size);

static void op_canvas_create(struct worker *w)
{
	int slot = pick_slot(w, CANVASES);
	struct obs_video_info ovi = video_info(32);
	/* A PROGRAM canvas holds references on its scenes, a DEVICE one does not. */
	uint32_t flags = past_c_bug(BUG_CANVAS_SOURCE_DESTROYED) && pick(w, 2) ? DEVICE : PROGRAM;
	obs_canvas_t *canvas = obs_canvas_create(random_name(w), &ovi, flags);
	if (!canvas)
		stress_fail("obs_canvas_create failed");
	put_canvas(slot, canvas);
}

static void op_canvas_remove(struct worker *w)
{
	put_canvas(pick_slot(w, CANVASES), NULL);
}

static void op_canvas_channel(struct worker *w)
{
	obs_canvas_t *canvas = take_canvas(pick_slot(w, CANVASES));
	if (!canvas)
		return;
	obs_scene_t *scene = pick(w, 3) ? take_scene(pick_arg(w, SCENES)) : NULL;
	obs_canvas_set_channel(canvas, 0, scene ? obs_scene_get_source(scene) : NULL);
	obs_scene_release(scene);
	obs_canvas_release(canvas);
}

static void check_found_canvas(obs_canvas_t *canvas, const char *lookup)
{
	if (!canvas)
		return;
	jitter();
	obs_canvas_t *again = obs_canvas_get_ref(canvas);
	if (!again)
		stress_fail("%s returned a canvas with no reference left", lookup);
	obs_canvas_release(again);
	obs_canvas_release(canvas);
}

static void op_canvas_by_name(struct worker *w)
{
	check_found_canvas(obs_get_canvas_by_name(random_name(w)), "obs_get_canvas_by_name");
}

static void op_canvas_scene_by_name(struct worker *w)
{
	obs_canvas_t *canvas = pick(w, 2) ? obs_get_main_canvas() : take_canvas(pick_slot(w, CANVASES));
	if (!canvas)
		return;
	check_found(obs_canvas_get_source_by_name(canvas, random_name(w)), "obs_canvas_get_source_by_name");
	obs_canvas_release(canvas);
}

/* ------------------------------------------------------------------------- */
/* One run: the workers, and what each of them may do */

enum op_group {
	OPS_SOURCES = 1 << 0,
	OPS_SCENES = 1 << 1,
	/* where no scene holds the sources, or past the bugs above */
	OPS_REMOVE = 1 << 2,
	OPS_RENAME = 1 << 3,
	/* only past its bug */
	OPS_SCENE_RENAME = 1 << 4,
};

static int past_bug_ops(void)
{
	int groups = 0;
	if (past_c_bug(BUG_UNGROUP_REMOVED_SOURCE))
		groups |= OPS_REMOVE;
	if (known_bug(BUG_RENAME_FREED_ITEM_HOTKEYS))
		groups |= OPS_RENAME;
	if (past_c_bug(BUG_RENAME_LEAVING_CANVAS))
		groups |= OPS_SCENE_RENAME;
	return groups;
}

static const struct op {
	const char *name;
	void (*run)(struct worker *w);
	int weight;
	int group;
} ops[] = {
	{"source create", op_source_create, 6, OPS_SOURCES},
	{"source release", op_source_release, 4, OPS_SOURCES},
	{"source remove", op_source_remove, 2, OPS_REMOVE},
	{"source rename", op_source_rename, 4, OPS_RENAME},
	{"source by name", op_source_by_name, 6, OPS_SOURCES},
	{"source by uuid", op_source_by_uuid, 6, OPS_SOURCES},
	{"source weak ref", op_source_weak, 3, OPS_SOURCES},
	{"source enum", op_source_enum, 3, OPS_SOURCES},
	{"source show/hide", op_source_show, 10, OPS_SOURCES},
	{"source channel", op_source_channel, 6, OPS_SOURCES},
	{"source render", op_source_render, 3, OPS_SOURCES},
	{"filter add", op_filter_add, 14, OPS_SOURCES},
	{"filter remove", op_filter_remove, 12, OPS_SOURCES},
	{"filter reorder", op_filter_reorder, 6, OPS_SOURCES},
	{"filter rename", op_filter_rename, 2, OPS_SOURCES},
	{"filter by name", op_filter_by_name, 3, OPS_SOURCES},
	{"filter copy", op_filter_copy, 1, OPS_SOURCES},
	{"scene create", op_scene_create, 4, OPS_SCENES},
	{"scene release", op_scene_release, 2, OPS_SCENES},
	{"scene rename", op_scene_rename, 2, OPS_SCENE_RENAME},
	{"scene enum", op_scene_enum, 2, OPS_SCENES},
	{"scene channel", op_scene_channel, 6, OPS_SCENES},
	{"item add", op_item_add, 16, OPS_SCENES},
	{"item visible", op_item_visible, 8, OPS_SCENES},
	{"item order", op_item_order, 4, OPS_SCENES},
	{"item remove", op_item_remove, 6, OPS_SCENES},
	{"group", op_group, 6, OPS_SCENES},
	{"ungroup", op_ungroup, 4, OPS_SCENES},
	{"group move item", op_group_move, 5, OPS_SCENES},
	{"canvas create", op_canvas_create, 2, OPS_SCENES},
	{"canvas remove", op_canvas_remove, 1, OPS_SCENES},
	{"canvas channel", op_canvas_channel, 4, OPS_SCENES},
	{"canvas by name", op_canvas_by_name, 2, OPS_SCENES},
	{"canvas scene", op_canvas_scene_by_name, 4, OPS_SCENES},
};

struct scenario {
	int groups;
	/* keep the objects from one run to the next */
	bool keep;
	/* reset the video between the runs */
	bool reset;
	/* shut down without releasing them */
	bool leave_alive;
};

static struct {
	int groups;
	int ops;
	uint64_t seed;
	pthread_barrier_t start;
} run;

static const struct op *pick_op(struct worker *w)
{
	int total = 0;
	for (size_t i = 0; i < OBS_COUNTOF(ops); i++)
		total += (ops[i].group & run.groups) ? ops[i].weight : 0;
	int left = pick(w, total);
	for (size_t i = 0;; i++) {
		if (!(ops[i].group & run.groups))
			continue;
		left -= ops[i].weight;
		if (left < 0)
			return &ops[i];
	}
}

static void *worker_thread(void *param)
{
	struct worker *w = param;
	w->rng = run.seed * 1000003 + (uint64_t)w->id;
	pthread_barrier_wait(&run.start);

	for (int i = 0; i < run.ops; i++) {
		const struct op *op = pick_op(w);
		log_begin(w, op->name);
		op->run(w);
		w->entry->done = true;
	}

	log_begin(w, "hide the shown");
	for (int i = 0; i < HELD_SHOWS; i++) {
		if (!w->shown[i])
			continue;
		obs_source_dec_showing(w->shown[i]);
		obs_source_release(w->shown[i]);
		w->shown[i] = NULL;
	}
	w->entry->done = true;
	return NULL;
}

static void run_workers(void)
{
	struct worker workers[WORKERS] = {0};
	pthread_t threads[WORKERS];
	pthread_barrier_init(&run.start, NULL, WORKERS);
	for (int i = 0; i < WORKERS; i++) {
		workers[i].id = i;
		if (pthread_create(&threads[i], NULL, worker_thread, &workers[i]) != 0)
			abort();
	}
	for (int i = 0; i < WORKERS; i++)
		pthread_join(threads[i], NULL);
	pthread_barrier_destroy(&run.start);
}

static void no_task(void *param)
{
	UNUSED_PARAMETER(param);
}

/* Returns once the renders queued so far ran: each holds a reference. */
static void finish_renders(void)
{
	obs_queue_task(OBS_TASK_GRAPHICS, no_task, NULL, true);
}

/* Drops every reference the test holds, then everything must go. */
static void release_all(void)
{
	for (uint32_t i = 0; i < CHANNELS; i++)
		obs_set_output_source(i, NULL);
	for (int i = 0; i < SCENES; i++)
		put_scene(i, NULL);
	for (int i = 0; i < CANVASES; i++)
		put_canvas(i, NULL);
	for (int i = 0; i < SOURCES; i++)
		put_source(i, NULL);
	finish_renders();

	/* The graphics thread can hold the last reference for one more tick, so
	 * the wait is for the destroy itself, with a bound that only a leak
	 * reaches. */
	for (int quiet = 0; instances_alive() > 0;) {
		while (obs_wait_for_destroy_queue())
			;
		if (os_event_timedwait(instance_gone, 1000) == 0)
			quiet = 0;
		else if (++quiet == 20)
			stress_fail("%ld objects are still alive after their last release", instances_alive());
	}
}

/* ------------------------------------------------------------------------- */
/* The child process */

static void child_log(int level, const char *format, va_list args, void *param)
{
	UNUSED_PARAMETER(param);
	if (level > LOG_ERROR)
		return;
	char message[200];
	vsnprintf(message, sizeof(message), format, args);
	stress_fail("libobs logged an error: %s", message);
}

static struct obs_video_info video_info(uint32_t size)
{
	return (struct obs_video_info){
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 500,
		.fps_den = 1,
		.base_width = size,
		.base_height = size,
		.output_width = size,
		.output_height = size,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
}

static bool reset_video(uint32_t size)
{
	struct obs_video_info ovi = video_info(size);
	return obs_reset_video(&ovi) == OBS_VIDEO_SUCCESS;
}

static int env_number(const char *name, int fallback)
{
	const char *value = getenv(name);
	int number = value ? atoi(value) : 0;
	return number > 0 ? number : fallback;
}

static int child_main(const struct scenario *scenario)
{
	struct worker self = {.id = MAIN_ROW};

	for (int i = 0; i < SCENES; i++)
		pthread_mutex_init(&scenes[i].edit, NULL);
	if (os_event_init(&instance_gone, OS_EVENT_TYPE_AUTO) != 0)
		return CHILD_FAILED;
	if (!obs_startup("en-US", NULL, NULL))
		return CHILD_NO_DISPLAY;
	if (!reset_video(64))
		stress_fail("obs_reset_video failed");
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai))
		stress_fail("obs_reset_audio failed");
	base_set_log_handler(child_log, NULL);
	obs_register_source(&input_info);
	obs_register_source(&filter_info);

	run.groups = scenario->groups;
	if (scenario->groups & OPS_SCENES)
		run.groups |= past_bug_ops();
	run.ops = env_number("OBS_STRESS_OPS", DEFAULT_OPS);
	uint64_t first = (uint64_t)env_number("OBS_STRESS_SEED", 1);
	uint64_t runs = (uint64_t)env_number("OBS_STRESS_RUNS", DEFAULT_RUNS);

	for (run.seed = first; run.seed < first + runs; run.seed++) {
		shared->seed = run.seed;
		log_begin(&self, "run workers");
		run_workers();
		self.entry->done = true;
		if (scenario->reset) {
			log_begin(&self, "reset video");
			/* A reset drops the graphics tasks that did not run yet. */
			finish_renders();
			if (!reset_video(run.seed % 2 ? 48 : 64))
				stress_fail("obs_reset_video failed with live objects");
			self.entry->done = true;
		}
		bool last = run.seed + 1 == first + runs;
		if (last ? scenario->leave_alive : scenario->keep)
			continue;
		log_begin(&self, "release all");
		release_all();
		self.entry->done = true;
	}

	/* A canvas left alive would release its channel's source after
	 * obs_shutdown() freed that source. */
	for (int i = 0; i < CANVASES; i++)
		put_canvas(i, NULL);
	log_begin(&self, "shutdown");
	obs_shutdown();
	self.entry->done = true;
	if (instances_alive() != 0)
		stress_fail("%ld objects are still alive after obs_shutdown", instances_alive());
	os_event_destroy(instance_gone);
	return CHILD_OK;
}

/* ------------------------------------------------------------------------- */
/* The parent process */

static void run_scenario(const char *name, const struct scenario *scenario)
{
	shared = mmap(NULL, sizeof(*shared), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	assert_true(shared != MAP_FAILED);
	int alive[2];
	assert_int_equal(pipe(alive), 0);
	fflush(NULL);

	pid_t child = fork();
	assert_true(child >= 0);
	if (child == 0) {
		/* cmocka's handlers would jump back into the test. */
		signal(SIGSEGV, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		signal(SIGFPE, SIG_DFL);
		signal(SIGILL, SIG_DFL);
		prctl(PR_SET_PDEATHSIG, SIGKILL);
		close(alive[0]);
		exit(child_main(scenario));
	}

	/* The child holds the only write end: its end of file is the exit. */
	close(alive[1]);
	struct pollfd wait = {.fd = alive[0], .events = POLLIN};
	int ready;
	do {
		ready = poll(&wait, 1, HANG_SECONDS * 1000);
	} while (ready < 0 && errno == EINTR);
	close(alive[0]);
	if (ready == 0)
		kill(child, SIGABRT); /* a core dump shows where each thread hangs */

	int status = 0;
	assert_int_equal(waitpid(child, &status, 0), child);
	int code = WIFEXITED(status) ? WEXITSTATUS(status) : -1;
	if (ready != 0 && code == CHILD_NO_DISPLAY) {
		munmap(shared, sizeof(*shared));
		fprintf(stderr, "skipped: libobs did not start (no display?)\n");
		skip();
	}
	if (ready != 0 && code == CHILD_OK) {
		munmap(shared, sizeof(*shared));
		return;
	}

	fprintf(stderr, "%s failed with seed %llu: ", name, (unsigned long long)shared->seed);
	if (ready == 0)
		fprintf(stderr, "it did not finish within %d s\n", HANG_SECONDS);
	else if (shared->failed)
		fprintf(stderr, "%s\n", shared->message);
	else if (WIFSIGNALED(status))
		fprintf(stderr, "signal %d (%s)\n", WTERMSIG(status), strsignal(WTERMSIG(status)));
	else
		fprintf(stderr, "exit code %d (a sanitizer report?)\n", code);
	print_log();
	fprintf(stderr, "run this seed again: OBS_STRESS_SEED=%llu OBS_STRESS_RUNS=1\n",
		(unsigned long long)shared->seed);
	munmap(shared, sizeof(*shared));
	fail();
}

static void sources_and_filters(void **state)
{
	UNUSED_PARAMETER(state);
	static const struct scenario scenario = {.groups = OPS_SOURCES | OPS_REMOVE | OPS_RENAME};
	run_scenario("sources_and_filters", &scenario);
}

static void scenes_groups_and_canvases(void **state)
{
	UNUSED_PARAMETER(state);
	static const struct scenario scenario = {.groups = OPS_SOURCES | OPS_SCENES};
	run_scenario("scenes_groups_and_canvases", &scenario);
}

static void video_resets_with_live_objects(void **state)
{
	UNUSED_PARAMETER(state);
	static const struct scenario scenario = {
		.groups = OPS_SOURCES | OPS_SCENES,
		.keep = true,
		.reset = true,
	};
	run_scenario("video_resets_with_live_objects", &scenario);
}

static void shutdown_with_live_objects(void **state)
{
	UNUSED_PARAMETER(state);
	static const struct scenario scenario = {.groups = OPS_SOURCES | OPS_SCENES, .keep = true, .leave_alive = true};
	run_scenario("shutdown_with_live_objects", &scenario);
}

int main(void)
{
	c_reference = loaded_c_reference();
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(sources_and_filters),
		cmocka_unit_test(scenes_groups_and_canvases),
		cmocka_unit_test(video_resets_with_live_objects),
		cmocka_unit_test(shutdown_with_live_objects),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
