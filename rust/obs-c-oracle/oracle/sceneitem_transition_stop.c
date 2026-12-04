/* Tier 3: the unchanged obs_sceneitem_transition_stop() of
 * libobs/obs-sceneitem-transition-stop.c.h (#6031) as
 * oracle_obs_sceneitem_transition_stop(), against the Rust export. Both run
 * through the same recording stand-ins for calldata_get_ptr(),
 * obs_source_remove_active_child(), obs_source_get_signal_handler() and
 * signal_handler_disconnect(), the export through the production adapter
 * (libobs/obs-sceneitem-transition-stop-fields.c.h, compiled here), so each
 * call is logged with its arguments, in order. A disconnect logs whether it
 * names the handler that runs (the original for the original, the export
 * for the export) and the "transition_stop" signal. Sources and handlers are
 * stand-in addresses nothing dereferences. Planted mutants of the original
 * run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <string.h>

#if defined(_MSC_VER)
#define STOP_TLS __declspec(thread)
#else
#define STOP_TLS _Thread_local
#endif

enum stop_op {
	OP_GET_PTR = 1,
	OP_REMOVE,
	OP_GET_HANDLER,
	OP_DISCONNECT,
};

#define STOP_LOG_MAX 16

struct stop_entry {
	unsigned op;
	uintptr_t a;
	uintptr_t b;
	uintptr_t c;
};

/* What the stand-ins answer: whether the calldata holds a "source" pointer
 * and which; how the handler lookup answers (0: NULL, 1: a handler for a
 * non-NULL source, 2: a handler for any source, NULL too). */
struct stop_script {
	bool found;
	uintptr_t source;
	unsigned handlers;
};

struct stop_log {
	struct stop_script script;
	signal_callback_t self;
	unsigned count;
	struct stop_entry entries[STOP_LOG_MAX];
};

static STOP_TLS struct stop_log *current_log;

static void record(unsigned op, uintptr_t a, uintptr_t b, uintptr_t c)
{
	struct stop_log *log = current_log;
	if (!log)
		return;
	if (log->count < STOP_LOG_MAX)
		log->entries[log->count] = (struct stop_entry){op, a, b, c};
	log->count++;
}

static bool rec_get_ptr(const calldata_t *data, const char *name, void *p_ptr)
{
	struct stop_log *log = current_log;
	record(OP_GET_PTR, (uintptr_t)data, name && strcmp(name, "source") == 0, 0);
	if (!log || !log->script.found)
		return false;
	void *source = (void *)log->script.source;
	memcpy(p_ptr, &source, sizeof(source));
	return true;
}

static void rec_remove(obs_source_t *parent, obs_source_t *child)
{
	record(OP_REMOVE, (uintptr_t)parent, (uintptr_t)child, 0);
}

static signal_handler_t *rec_get_handler(const obs_source_t *source)
{
	struct stop_log *log = current_log;
	record(OP_GET_HANDLER, (uintptr_t)source, 0, 0);
	unsigned handlers = log ? log->script.handlers : 0;
	if (handlers == 0 || (handlers == 1 && !source))
		return NULL;
	return (signal_handler_t *)(((uintptr_t)source ^ 0x5a50) | 0x10);
}

static void rec_disconnect(signal_handler_t *handler, const char *signal, signal_callback_t callback, void *data)
{
	struct stop_log *log = current_log;
	uintptr_t which = log && callback == log->self ? 1 : 2;
	if (!signal || strcmp(signal, "transition_stop") != 0)
		which |= 4;
	record(OP_DISCONNECT, (uintptr_t)handler, which, (uintptr_t)data);
}

#define calldata_get_ptr rec_get_ptr
#define obs_source_remove_active_child rec_remove
#define obs_source_get_signal_handler rec_get_handler
#define signal_handler_disconnect rec_disconnect
/* The production adapter the Rust export calls; its disconnect names the
 * export. */
#include "libobs/obs-sceneitem-transition-stop-fields.c.h"
/* The original, naming itself. */
#define obs_sceneitem_transition_stop oracle_obs_sceneitem_transition_stop
#include "libobs/obs-sceneitem-transition-stop.c.h"
#undef obs_sceneitem_transition_stop

/* Planted mutants of the original, each one change. */
static void mutant_no_remove(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_disconnect(sh, "transition_stop", mutant_no_remove, parent);
}

static void mutant_no_disconnect(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	obs_source_remove_active_child(parent, transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	(void)sh;
}

static void mutant_disconnect_first(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_disconnect(sh, "transition_stop", mutant_disconnect_first, parent);
	obs_source_remove_active_child(parent, transition);
}

static void mutant_checks_source(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	obs_source_remove_active_child(parent, transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh && transition)
		signal_handler_disconnect(sh, "transition_stop", mutant_checks_source, parent);
}

static void mutant_swapped_remove(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	obs_source_remove_active_child(transition, parent);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_disconnect(sh, "transition_stop", mutant_swapped_remove, parent);
}

static void mutant_parent_handler(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	obs_source_remove_active_child(parent, transition);
	signal_handler_t *sh = obs_source_get_signal_handler(parent);
	if (sh)
		signal_handler_disconnect(sh, "transition_stop", mutant_parent_handler, parent);
}

static void mutant_wrong_data(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	obs_source_remove_active_child(parent, transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_disconnect(sh, "transition_stop", mutant_wrong_data, transition);
}

static void mutant_wrong_signal(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	obs_source_remove_active_child(parent, transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_disconnect(sh, "transition_start", mutant_wrong_signal, parent);
}

static void mutant_wrong_key(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition = NULL;
	calldata_get_ptr(calldata, "transition", &transition);
	obs_source_remove_active_child(parent, transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_disconnect(sh, "transition_stop", mutant_wrong_key, parent);
}

static void mutant_wrong_callback(void *data, calldata_t *calldata)
{
	obs_source_t *parent = data;
	obs_source_t *transition;
	calldata_get_ptr(calldata, "source", &transition);
	obs_source_remove_active_child(parent, transition);
	signal_handler_t *sh = obs_source_get_signal_handler(transition);
	if (sh)
		signal_handler_disconnect(sh, "transition_stop", oracle_obs_sceneitem_transition_stop, parent);
}

#undef signal_handler_disconnect
#undef obs_source_get_signal_handler
#undef obs_source_remove_active_child
#undef calldata_get_ptr

#define STOP_MUTANTS 10

static const signal_callback_t mutants[STOP_MUTANTS] = {
	mutant_no_remove,      mutant_no_disconnect,  mutant_disconnect_first, mutant_checks_source,
	mutant_swapped_remove, mutant_parent_handler, mutant_wrong_data,       mutant_wrong_signal,
	mutant_wrong_key,      mutant_wrong_callback,
};

unsigned oracle_sceneitem_transition_stop_probe(signal_callback_t actual, uintptr_t parent, uintptr_t calldata,
						uintptr_t source, unsigned handlers);
unsigned oracle_sceneitem_transition_stop_missing(uintptr_t parent, uintptr_t calldata, unsigned handlers,
						  signal_callback_t rust);
unsigned oracle_sceneitem_transition_stop_mutants(void);
signal_callback_t oracle_sceneitem_transition_stop_mutant(unsigned index);

static unsigned run(struct stop_log *log, signal_callback_t handler, uintptr_t parent, uintptr_t calldata)
{
	log->self = handler;
	current_log = log;
	handler((void *)parent, (calldata_t *)calldata);
	current_log = NULL;
	return log->count;
}

/* Field by field: an entry has padding after `op`, which a compound literal
 * assignment may fill with stack bytes (MSVC does, #6035), so memcmp() over
 * entries compares garbage. */
static bool logs_equal(const struct stop_log *a, const struct stop_log *b)
{
	if (a->count != b->count)
		return false;
	unsigned count = a->count < STOP_LOG_MAX ? a->count : STOP_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct stop_entry *x = &a->entries[i], *y = &b->entries[i];
		if (x->op != y->op || x->a != y->a || x->b != y->b || x->c != y->c)
			return false;
	}
	return true;
}

/* Run `expected` and `actual` on the same signal and compare their logs.
 * Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(signal_callback_t expected, signal_callback_t actual, uintptr_t parent, uintptr_t calldata,
			struct stop_script script)
{
	struct stop_log logs[2];
	memset(logs, 0, sizeof(logs));
	logs[0].script = script;
	logs[1].script = script;
	run(&logs[0], expected, parent, calldata);
	run(&logs[1], actual, parent, calldata);
	unsigned result = 0;
	if (logs[0].count > STOP_LOG_MAX || logs[1].count > STOP_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	return result;
}

/* The original against `actual` (the Rust export or a mutant) on a calldata
 * whose "source" is `source`. */
unsigned oracle_sceneitem_transition_stop_probe(signal_callback_t actual, uintptr_t parent, uintptr_t calldata,
						uintptr_t source, unsigned handlers)
{
	struct stop_script script = {true, source, handlers};
	return compare(oracle_obs_sceneitem_transition_stop, actual, parent, calldata, script);
}

/* A calldata without "source": the original's local is uninitialized there,
 * so `rust` is compared with the original on a NULL "source". */
unsigned oracle_sceneitem_transition_stop_missing(uintptr_t parent, uintptr_t calldata, unsigned handlers,
						  signal_callback_t rust)
{
	struct stop_log logs[2];
	memset(logs, 0, sizeof(logs));
	logs[0].script = (struct stop_script){true, 0, handlers};
	logs[1].script = (struct stop_script){false, 0, handlers};
	run(&logs[0], oracle_obs_sceneitem_transition_stop, parent, calldata);
	run(&logs[1], rust, parent, calldata);
	return logs_equal(&logs[0], &logs[1]) ? 0 : 1;
}

unsigned oracle_sceneitem_transition_stop_mutants(void)
{
	return STOP_MUTANTS;
}

signal_callback_t oracle_sceneitem_transition_stop_mutant(unsigned index)
{
	return index < STOP_MUTANTS ? mutants[index] : NULL;
}
