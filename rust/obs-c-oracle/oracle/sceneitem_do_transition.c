/* Tier 3: the unchanged obs_sceneitem_do_transition() and
 * stop_item_transition() of libobs/obs-sceneitem-do-transition.c.h (#6037)
 * as oracle_obs_sceneitem_do_transition(), against the Rust export. Both run
 * on the same real-layout item (its show_transition, hide_transition and
 * source set to stand-in addresses nothing dereferences) and through the
 * same recording stand-ins for every libobs call, the export through the
 * production adapter (libobs/obs-sceneitem-do-transition-fields.c.h,
 * compiled here), so each call is logged with its arguments, in order. A
 * connect logs whether it names obs_sceneitem_transition_stop and the
 * "transition_stop" signal. Planted mutants of the original run through the
 * same probe.
 *
 * Intentional difference (#7783): the adapter reads the slots and the
 * transition under the parent's video lock and gives references, which the
 * Rust core releases; the original borrows them with no lock. Those calls
 * (obs_sceneitem_fields_lock(), obs_sceneitem_fields_unlock(),
 * obs_source_get_ref(), obs_source_release()) are not logged: they are
 * checked apart, so the logs still compare call for call. Bit 2 of a probe
 * says a reference was taken outside the lock, a released transition was
 * used again, or a reference was not given back. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <string.h>

#if defined(_MSC_VER)
#define DO_TLS __declspec(thread)
#else
#define DO_TLS _Thread_local
#endif

enum do_op {
	OP_RUNNING = 1,
	OP_FORCE_STOP,
	OP_CLEAR,
	OP_GET,
	OP_DURATION,
	OP_WIDTH,
	OP_HEIGHT,
	OP_SET_SIZE,
	OP_ALIGNMENT,
	OP_SCALE_TYPE,
	OP_GET_SCENE,
	OP_SCENE_SOURCE,
	OP_ADD_CHILD,
	OP_HANDLER,
	OP_CONNECT,
	OP_SET,
	OP_START,
};

#define DO_LOG_MAX 32

struct do_entry {
	unsigned op;
	uintptr_t a;
	uintptr_t b;
	uintptr_t c;
	uintptr_t d;
};

/* The item and what the stand-ins answer, as the Rust test passes it. */
struct do_script {
	uintptr_t show;
	uintptr_t hide;
	uintptr_t source;
	/* obs_sceneitem_get_transition(item, visible), hide then show. */
	uintptr_t transitions[2];
	/* The transitions scene_transition_active() reports running. */
	uintptr_t running[2];
	uintptr_t scene;
	uintptr_t parent;
	/* obs_sceneitem_get_transition_duration(item, visible), hide then show. */
	uint32_t durations[2];
	uint32_t cx;
	uint32_t cy;
	/* 0: no signal handler; 1: one for a non-NULL source; 2: one for any. */
	uint32_t handlers;
	bool visible;
	bool null_item;
};

#define DO_REFS_MAX 8

/* The references the adapter took, by transition. */
struct do_ref {
	uintptr_t transition;
	unsigned held;
};

struct do_log {
	const struct do_script *script;
	unsigned count;
	struct do_entry entries[DO_LOG_MAX];
	unsigned locked;
	unsigned nrefs;
	struct do_ref refs[DO_REFS_MAX];
	bool bad_ref;
};

static DO_TLS struct do_log *current_log;

static void record(unsigned op, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d)
{
	struct do_log *log = current_log;
	if (!log)
		return;
	if (log->count < DO_LOG_MAX)
		log->entries[log->count] = (struct do_entry){op, a, b, c, d};
	log->count++;
}

static struct do_ref *find_ref(uintptr_t transition)
{
	struct do_log *log = current_log;
	for (unsigned i = 0; log && i < log->nrefs; i++)
		if (log->refs[i].transition == transition)
			return &log->refs[i];
	return NULL;
}

/* A call on `transition`: once its reference is given back it must not be
 * used again. The original takes none, so nothing is checked for it. */
static void note_use(const obs_source_t *transition)
{
	struct do_ref *ref = find_ref((uintptr_t)transition);
	if (ref && ref->held == 0)
		current_log->bad_ref = true;
}

static obs_scene_t *rec_fields_lock(const obs_sceneitem_t *item)
{
	if (current_log)
		current_log->locked++;
	return item->parent;
}

static void rec_fields_unlock(obs_scene_t *scene)
{
	(void)scene;
	if (current_log && current_log->locked-- == 0)
		current_log->bad_ref = true;
}

static obs_source_t *rec_get_ref(obs_source_t *source)
{
	struct do_log *log = current_log;
	if (!log || !source)
		return source;
	if (!log->locked)
		log->bad_ref = true;
	struct do_ref *ref = find_ref((uintptr_t)source);
	if (!ref) {
		if (log->nrefs == DO_REFS_MAX) {
			log->bad_ref = true;
			return source;
		}
		ref = &log->refs[log->nrefs++];
		ref->transition = (uintptr_t)source;
	}
	ref->held++;
	return source;
}

static void rec_release(obs_source_t *source)
{
	if (!current_log || !source)
		return;
	struct do_ref *ref = find_ref((uintptr_t)source);
	if (!ref || ref->held == 0)
		current_log->bad_ref = true;
	else
		ref->held--;
}

static const struct do_script *script(void)
{
	static const struct do_script none = {0};
	return current_log ? current_log->script : &none;
}

static bool rec_running(obs_source_t *transition)
{
	note_use(transition);
	record(OP_RUNNING, (uintptr_t)transition, 0, 0, 0);
	const struct do_script *s = script();
	return transition && ((uintptr_t)transition == s->running[0] || (uintptr_t)transition == s->running[1]);
}

static void rec_force_stop(obs_source_t *transition)
{
	note_use(transition);
	record(OP_FORCE_STOP, (uintptr_t)transition, 0, 0, 0);
}

static void rec_clear(obs_source_t *transition)
{
	note_use(transition);
	record(OP_CLEAR, (uintptr_t)transition, 0, 0, 0);
}

static obs_source_t *rec_get(const obs_sceneitem_t *item, bool show)
{
	record(OP_GET, (uintptr_t)item, show, 0, 0);
	return (obs_source_t *)script()->transitions[show ? 1 : 0];
}

static uint32_t rec_duration(const obs_sceneitem_t *item, bool show)
{
	record(OP_DURATION, (uintptr_t)item, show, 0, 0);
	return script()->durations[show ? 1 : 0];
}

static uint32_t rec_width(obs_source_t *source)
{
	record(OP_WIDTH, (uintptr_t)source, 0, 0, 0);
	return script()->cx;
}

static uint32_t rec_height(obs_source_t *source)
{
	record(OP_HEIGHT, (uintptr_t)source, 0, 0, 0);
	return script()->cy;
}

static void rec_set_size(obs_source_t *transition, uint32_t cx, uint32_t cy)
{
	note_use(transition);
	record(OP_SET_SIZE, (uintptr_t)transition, cx, cy, 0);
}

static void rec_alignment(obs_source_t *transition, uint32_t alignment)
{
	note_use(transition);
	record(OP_ALIGNMENT, (uintptr_t)transition, alignment, 0, 0);
}

static void rec_scale_type(obs_source_t *transition, enum obs_transition_scale_type type)
{
	note_use(transition);
	record(OP_SCALE_TYPE, (uintptr_t)transition, (uintptr_t)type, 0, 0);
}

static obs_scene_t *rec_get_scene(const obs_sceneitem_t *item)
{
	record(OP_GET_SCENE, (uintptr_t)item, 0, 0, 0);
	return (obs_scene_t *)script()->scene;
}

static obs_source_t *rec_scene_source(const obs_scene_t *scene)
{
	record(OP_SCENE_SOURCE, (uintptr_t)scene, 0, 0, 0);
	return (obs_source_t *)script()->parent;
}

static bool rec_add_child(obs_source_t *parent, obs_source_t *child)
{
	note_use(child);
	record(OP_ADD_CHILD, (uintptr_t)parent, (uintptr_t)child, 0, 0);
	return true;
}

static signal_handler_t *rec_handler(const obs_source_t *source)
{
	note_use(source);
	record(OP_HANDLER, (uintptr_t)source, 0, 0, 0);
	uint32_t handlers = script()->handlers;
	if (handlers == 0 || (handlers == 1 && !source))
		return NULL;
	return (signal_handler_t *)(((uintptr_t)source ^ 0x5a50) | 0x10);
}

void obs_sceneitem_transition_stop(void *data, calldata_t *calldata);

static void rec_connect(signal_handler_t *handler, const char *signal, signal_callback_t callback, void *data)
{
	uintptr_t which = callback == obs_sceneitem_transition_stop ? 1 : 2;
	if (!signal || strcmp(signal, "transition_stop") != 0)
		which |= 4;
	record(OP_CONNECT, (uintptr_t)handler, which, (uintptr_t)data, 0);
}

static void rec_set(obs_source_t *transition, obs_source_t *source)
{
	note_use(transition);
	record(OP_SET, (uintptr_t)transition, (uintptr_t)source, 0, 0);
}

static bool rec_start(obs_source_t *transition, enum obs_transition_mode mode, uint32_t duration_ms, obs_source_t *dest)
{
	note_use(transition);
	record(OP_START, (uintptr_t)transition, (uintptr_t)mode, duration_ms, (uintptr_t)dest);
	return true;
}

#define obs_transition_force_stop rec_force_stop
#define obs_transition_clear rec_clear
#define obs_sceneitem_get_transition rec_get
#define obs_sceneitem_get_transition_duration rec_duration
#define obs_source_get_width rec_width
#define obs_source_get_height rec_height
#define obs_transition_set_size rec_set_size
#define obs_transition_set_alignment rec_alignment
#define obs_transition_set_scale_type rec_scale_type
#define obs_sceneitem_get_scene rec_get_scene
#define obs_scene_get_source rec_scene_source
#define obs_source_add_active_child rec_add_child
#define obs_source_get_signal_handler rec_handler
#define signal_handler_connect rec_connect
#define obs_transition_set rec_set
#define obs_transition_start rec_start

/* The production adapter the Rust export calls; scene_transition_active() is
 * static in obs-scene.c.h, so it reaches the stand-in here. */
#define scene_transition_active rec_running
#define obs_sceneitem_fields_lock rec_fields_lock
#define obs_sceneitem_fields_unlock rec_fields_unlock
#define obs_source_get_ref rec_get_ref
#define obs_source_release rec_release
#include "libobs/obs-sceneitem-do-transition-fields.c.h"
#undef obs_source_release
#undef obs_source_get_ref
#undef obs_sceneitem_fields_unlock
#undef obs_sceneitem_fields_lock
#undef scene_transition_active

/* The original, which reaches scene_transition_active() through the
 * adapter's obs_sceneitem_do_transition_running(). */
#define obs_sceneitem_do_transition oracle_obs_sceneitem_do_transition
void oracle_obs_sceneitem_do_transition(obs_sceneitem_t *item, bool visible);
#include "libobs/obs-sceneitem-do-transition.c.h"
#undef obs_sceneitem_do_transition

typedef void (*do_transition_fn)(obs_sceneitem_t *item, bool visible);

/* Planted mutants of the original, each one change. */
static void stop_clear_first(obs_source_t *transition)
{
	if (!obs_sceneitem_do_transition_running(transition))
		return;
	obs_transition_clear(transition);
	obs_transition_force_stop(transition);
}

static void stop_unchecked(obs_source_t *transition)
{
	(void)obs_sceneitem_do_transition_running(transition);
	obs_transition_force_stop(transition);
	obs_transition_clear(transition);
}

static void stop_no_clear(obs_source_t *transition)
{
	if (!obs_sceneitem_do_transition_running(transition))
		return;
	obs_transition_force_stop(transition);
}

/* The original's body with each step a parameter: `stop` the helper, then
 * the switches. */
struct mutant_shape {
	void (*stop)(obs_source_t *transition);
	bool skip_show_stop;
	bool skip_hide_stop;
	bool swap_size;
	bool no_default;
	bool duration_late;
	bool connect_first;
	bool swap_branches;
	uint32_t alignment;
	enum obs_transition_scale_type scale;
};

static void mutant_body(const struct mutant_shape *m, obs_sceneitem_t *item, bool visible)
{
	if (!item)
		return;

	if (!m->skip_show_stop)
		m->stop(item->show_transition);
	if (!m->skip_hide_stop)
		m->stop(item->hide_transition);

	obs_source_t *transition = obs_sceneitem_get_transition(item, visible);
	if (!transition)
		return;

	uint32_t duration = 0;
	if (!m->duration_late)
		duration = obs_sceneitem_get_transition_duration(item, visible);

	const uint32_t cx = obs_source_get_width(item->source);
	const uint32_t cy = obs_source_get_height(item->source);
	if (m->swap_size)
		obs_transition_set_size(transition, cy, cx);
	else
		obs_transition_set_size(transition, cx, cy);
	obs_transition_set_alignment(transition, m->alignment);
	obs_transition_set_scale_type(transition, m->scale);

	if (m->duration_late)
		duration = obs_sceneitem_get_transition_duration(item, visible);
	if (duration == 0 && !m->no_default)
		duration = 300;

	obs_scene_t *scene = obs_sceneitem_get_scene(item);
	obs_source_t *parent = obs_scene_get_source(scene);
	if (!m->connect_first)
		obs_source_add_active_child(parent, transition);

	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_connect(sh, "transition_stop", obs_sceneitem_transition_stop, parent);
	if (m->connect_first)
		obs_source_add_active_child(parent, transition);

	if (!visible != m->swap_branches) {
		obs_transition_set(transition, item->source);
		obs_transition_start(transition, OBS_TRANSITION_MODE_AUTO, duration, NULL);
	} else {
		obs_transition_set(transition, NULL);
		obs_transition_start(transition, OBS_TRANSITION_MODE_AUTO, duration, item->source);
	}
}

static void stop_original(obs_source_t *transition)
{
	stop_item_transition(transition);
}

#define DO_MUTANTS 12

static const struct mutant_shape shapes[DO_MUTANTS] = {
	{.stop = stop_original, .skip_show_stop = true},
	{.stop = stop_original, .skip_hide_stop = true},
	{.stop = stop_clear_first},
	{.stop = stop_unchecked},
	{.stop = stop_no_clear},
	{.stop = stop_original, .swap_size = true},
	{.stop = stop_original, .no_default = true},
	{.stop = stop_original, .duration_late = true},
	{.stop = stop_original, .connect_first = true},
	{.stop = stop_original, .swap_branches = true},
	{.stop = stop_original, .alignment = OBS_ALIGN_LEFT, .scale = OBS_TRANSITION_SCALE_ASPECT},
	{.stop = stop_original, .alignment = OBS_ALIGN_CENTER, .scale = OBS_TRANSITION_SCALE_STRETCH},
};

static DO_TLS const struct mutant_shape *current_shape;

static void mutant(obs_sceneitem_t *item, bool visible)
{
	struct mutant_shape m = *current_shape;
	if (m.alignment == 0 && m.scale == 0)
		m.scale = OBS_TRANSITION_SCALE_ASPECT;
	mutant_body(&m, item, visible);
}

#undef obs_transition_start
#undef obs_transition_set
#undef signal_handler_connect
#undef obs_source_get_signal_handler
#undef obs_source_add_active_child
#undef obs_scene_get_source
#undef obs_sceneitem_get_scene
#undef obs_transition_set_scale_type
#undef obs_transition_set_alignment
#undef obs_transition_set_size
#undef obs_source_get_height
#undef obs_source_get_width
#undef obs_sceneitem_get_transition_duration
#undef obs_sceneitem_get_transition
#undef obs_transition_clear
#undef obs_transition_force_stop

unsigned oracle_sceneitem_do_transition_probe(do_transition_fn actual, const struct do_script *script);
unsigned oracle_sceneitem_do_transition_mutants(void);
unsigned oracle_sceneitem_do_transition_mutant_probe(unsigned index, const struct do_script *script);

static void run(struct do_log *log, do_transition_fn fn, const struct do_script *s)
{
	struct obs_scene_item item;
	memset(&item, 0, sizeof(item));
	item.show_transition = (obs_source_t *)s->show;
	item.hide_transition = (obs_source_t *)s->hide;
	item.source = (obs_source_t *)s->source;
	log->script = s;
	current_log = log;
	fn(s->null_item ? NULL : &item, s->visible);
	current_log = NULL;
	/* The item's address differs between runs: log it as 1. */
	for (unsigned i = 0; i < log->count && i < DO_LOG_MAX; i++) {
		struct do_entry *e = &log->entries[i];
		if (e->op == OP_GET || e->op == OP_DURATION || e->op == OP_GET_SCENE)
			e->a = e->a == (uintptr_t)&item ? 1 : 2;
	}
}

/* Field by field: an entry has padding after `op`, which a compound literal
 * assignment may fill with stack bytes (MSVC does, #6035), so memcmp() over
 * entries compares garbage. */
static bool logs_equal(const struct do_log *a, const struct do_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < DO_LOG_MAX ? a->count : DO_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct do_entry *x = &a->entries[i], *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->b != y->b || x->c != y->c || x->d != y->d)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed; bit 2: `actual` took a
 * reference outside the lock, used a transition after giving it back, or
 * kept one. */
static unsigned compare(do_transition_fn expected, do_transition_fn actual, const struct do_script *s)
{
	struct do_log logs[2];
	memset(logs, 0, sizeof(logs));
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > DO_LOG_MAX || logs[1].count > DO_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	bool kept = logs[1].locked != 0;
	for (unsigned i = 0; i < logs[1].nrefs; i++)
		kept |= logs[1].refs[i].held != 0;
	if (logs[1].bad_ref || kept)
		result |= 4;
	return result;
}

/* The original against `actual`, the Rust export. */
unsigned oracle_sceneitem_do_transition_probe(do_transition_fn actual, const struct do_script *script)
{
	return compare(oracle_obs_sceneitem_do_transition, actual, script);
}

unsigned oracle_sceneitem_do_transition_mutants(void)
{
	return DO_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_sceneitem_do_transition_mutant_probe(unsigned index, const struct do_script *script)
{
	if (index >= DO_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_sceneitem_do_transition, mutant, script);
	current_shape = NULL;
	return result;
}
