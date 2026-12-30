/* Tier 3 (#6655): the unchanged obs_encoder_profiler_enum() and
 * obs_output_profiler_enum() of libobs/obs-encoder-profiler-enum.c.h and
 * libobs/obs-output-profiler-enum.c.h, renamed oracle_*, against the Rust
 * exports.
 *
 * Both run over the same real-layout list: a core of their own (the probing
 * thread's, so the source profiler tests of the same binary keep an empty
 * one) holding real struct obs_encoder or struct obs_output objects linked
 * by context.next, with the serial, name, owner, type or flags and profiler
 * counters the Rust test scripts. The exports reach them through the
 * production adapter (libobs/obs-profiler-enum-fields.c.h, compiled here
 * under its own names, the one definition of each adapter in the oracle
 * library). The list mutexes are recording stand-ins (which mutex, and the
 * depth), as are obs_context_owner() and the atomic load and exchange, which
 * record any read made without the lock. The callback records each info
 * (serial, name and plugin by identity, kind bit, totals and slowest call),
 * the lock depth and mutex held at that moment, its param, and the slowest
 * call stored in the object it reports. After the call the log gets every
 * object's counters and the final depth. Planted mutants of the original
 * run through the same probe. */
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define PE_TLS __declspec(thread)
#else
#define PE_TLS _Thread_local
#endif

#define PE_MAX_OBJECTS 8
#define PE_LOG_MAX 64

enum pe_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_UNLOCKED_READ,
	OP_INFO,
	OP_STATE,
	OP_END,
};

/* One listed object as the Rust test scripts it. */
struct pe_object {
	uint64_t serial;
	int64_t ns;
	int64_t calls;
	int64_t max_ns;
	/* An encoder's info.type, an output's info.flags. */
	uint32_t kind_word;
	/* An index into pe_names; the last name is NULL. */
	uint8_t name;
	/* 0: no owner; else 1 + an index into pe_modules, whose last mod_name
	 * is NULL. */
	uint8_t owner;
	uint8_t pad[2];
};

struct pe_script {
	/* 0: the encoder list; 1: the output list. */
	uint8_t list;
	uint8_t count;
	uint8_t pad[6];
	struct pe_object objects[PE_MAX_OBJECTS];
};

struct pe_entry {
	unsigned op;
	int64_t v[4];
};

struct pe_log {
	unsigned count;
	struct pe_entry entries[PE_LOG_MAX];
};

struct pe_run {
	struct pe_log *log;
	const struct pe_script *script;
	struct obs_core *core;
	struct obs_encoder *encoders;
	struct obs_output *outputs;
	size_t count;
	int depth;
	int held;
	unsigned reported;
};

static PE_TLS struct pe_run *current_run;
static struct obs_core pe_empty_core;
static char pe_param;

static char pe_name0[] = "Stream";
static char pe_name1[] = "Record";
static char pe_name2[] = "";
static char *const pe_names[4] = {pe_name0, pe_name1, pe_name2, NULL};
static char pe_mod0[] = "obs-x264";
static char pe_mod1[] = "obs-outputs";
static struct obs_module pe_modules[3] = {{.mod_name = pe_mod0}, {.mod_name = pe_mod1}, {.mod_name = NULL}};

static void record(struct pe_run *run, unsigned op, int64_t a, int64_t b, int64_t c, int64_t d)
{
	struct pe_log *log = run->log;
	if (log->count < PE_LOG_MAX) {
		struct pe_entry *e = &log->entries[log->count];
		e->op = op;
		e->v[0] = a;
		e->v[1] = b;
		e->v[2] = c;
		e->v[3] = d;
	}
	log->count++;
}

/* The probing thread's core, else an empty one. */
static struct obs_core *pe_core(void)
{
	return current_run ? current_run->core : &pe_empty_core;
}

/* 1: the encoder list's mutex; 2: the output list's; 3: another. */
static int mutex_id(const pthread_mutex_t *mutex)
{
	const struct obs_core *core = current_run->core;
	return mutex == &core->data.encoders_mutex ? 1 : mutex == &core->data.outputs_mutex ? 2 : 3;
}

static int pe_lock(pthread_mutex_t *mutex)
{
	if (current_run) {
		current_run->depth++;
		current_run->held = mutex_id(mutex);
		record(current_run, OP_LOCK, mutex_id(mutex), current_run->depth, 0, 0);
	}
	return 0;
}

static int pe_unlock(pthread_mutex_t *mutex)
{
	if (current_run) {
		record(current_run, OP_UNLOCK, mutex_id(mutex), current_run->depth, 0, 0);
		current_run->depth--;
	}
	return 0;
}

static void check_locked(int64_t what)
{
	if (current_run && current_run->depth <= 0)
		record(current_run, OP_UNLOCKED_READ, what, 0, 0, 0);
}

static obs_module_t *pe_owner(const struct obs_context_data *context)
{
	check_locked(1);
	return context->owner;
}

static long pe_load_long(const volatile long *ptr)
{
	check_locked(2);
	return *ptr;
}

static long pe_exchange_long(volatile long *ptr, long val)
{
	check_locked(3);
	long old = *ptr;
	*ptr = val;
	return old;
}

#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock pe_lock
#define pthread_mutex_unlock pe_unlock
#define obs_context_owner pe_owner
#define os_atomic_load_long pe_load_long
#define os_atomic_exchange_long pe_exchange_long
#define obs (pe_core())

/* The production adapter the Rust exports call, under its real names. */
/* The live walks go through the registry (#7702). Here they walk the fixture's
 * list, as the C reference does. */
struct obs_context_data *pe_registry_first(int type);
struct obs_context_data *pe_registry_next(struct obs_context_data *context);
struct obs_context_data *pe_source_registry_walk(bool public_only, uint64_t *place);
struct obs_context_data *pe_canvas_list_walk(bool named_only, uint64_t *place);
#define obs_context_registry_first pe_registry_first
#define obs_context_registry_next pe_registry_next
#define obs_source_registry_walk pe_source_registry_walk
#define obs_canvas_list_walk pe_canvas_list_walk
#include "libobs/obs-context-registry-reference.c.h"
#include "libobs/obs-profiler-enum-fields.c.h"
#undef obs_canvas_list_walk
#undef obs_source_registry_walk
#undef obs_context_registry_next
#undef obs_context_registry_first

/* The originals. */
#define obs_encoder_profiler_enum oracle_obs_encoder_profiler_enum
#define obs_output_profiler_enum oracle_obs_output_profiler_enum
void oracle_obs_encoder_profiler_enum(void (*cb)(void *param, const struct obs_encoder_profiler_info *info),
				      void *param);
void oracle_obs_output_profiler_enum(void (*cb)(void *param, const struct obs_output_profiler_info *info), void *param);
#include "libobs/obs-encoder-profiler-enum.c.h"
#include "libobs/obs-output-profiler-enum.c.h"
#undef obs_output_profiler_enum
#undef obs_encoder_profiler_enum

/* Planted mutants of the originals, each one change. */
struct mutant_shape {
	bool cb_unlocked;
	bool max_ns_loaded;
	bool ns_reset;
	bool owner_ignored;
	bool kind_wrong;
	bool skip_first;
	bool stop_after_first;
	bool relock_per_entry;
	bool wrong_mutex;
	bool max_ns_after_cb;
	bool calls_as_ns;
};

static PE_TLS const struct mutant_shape *current_shape;

#define MUTANT_WALK(fn, info_type, mutex, other_mutex, first, object_type, kind_expr, ns_f, calls_f, max_f)          \
	static void fn(void (*cb)(void *param, const struct info_type *info), void *param)                           \
	{                                                                                                            \
		const struct mutant_shape *m = current_shape;                                                        \
		pthread_mutex_t *lock = m->wrong_mutex ? &obs->data.other_mutex : &obs->data.mutex;                  \
		pthread_mutex_lock(lock);                                                                            \
		bool first_seen = false;                                                                             \
		for (struct object_type *o = obs->data.first; o; o = (struct object_type *)o->context.next) {        \
			if (m->skip_first && !first_seen) {                                                          \
				first_seen = true;                                                                   \
				continue;                                                                            \
			}                                                                                            \
			const obs_module_t *owner = obs_context_owner(&o->context);                                  \
			uint32_t ns = (uint32_t)os_atomic_load_long(m->calls_as_ns ? &o->calls_f : &o->ns_f);        \
			if (m->ns_reset)                                                                             \
				os_atomic_exchange_long(&o->ns_f, 0);                                                \
			uint32_t max_ns = (m->max_ns_loaded || m->max_ns_after_cb)                                   \
						  ? (uint32_t)os_atomic_load_long(&o->max_f)                         \
						  : (uint32_t)os_atomic_exchange_long(&o->max_f, 0);                 \
			const struct info_type info = {                                                              \
				.serial = o->profiler_serial,                                                        \
				.name = o->context.name,                                                             \
				.plugin = owner && !m->owner_ignored ? owner->mod_name : NULL,                       \
				.kind_expr,                                                                          \
				.ns = ns,                                                                            \
				.calls = (uint32_t)os_atomic_load_long(&o->calls_f),                                 \
				.max_ns = max_ns,                                                                    \
			};                                                                                           \
			if (m->cb_unlocked)                                                                          \
				pthread_mutex_unlock(lock);                                                          \
			cb(param, &info);                                                                            \
			if (m->cb_unlocked)                                                                          \
				pthread_mutex_lock(lock);                                                            \
			if (m->max_ns_after_cb)                                                                      \
				os_atomic_exchange_long(&o->max_f, 0);                                               \
			if (m->stop_after_first)                                                                     \
				break;                                                                               \
			if (m->relock_per_entry) {                                                                   \
				pthread_mutex_unlock(lock);                                                          \
				pthread_mutex_lock(lock);                                                            \
			}                                                                                            \
		}                                                                                                    \
		pthread_mutex_unlock(lock);                                                                          \
	}

MUTANT_WALK(mutant_encoders, obs_encoder_profiler_info, encoders_mutex, outputs_mutex, first_encoder, obs_encoder,
	    video = m->kind_wrong ? o->info.type != OBS_ENCODER_AUDIO : o->info.type == OBS_ENCODER_VIDEO, profiler_ns,
	    profiler_calls, profiler_max_ns)
MUTANT_WALK(mutant_outputs, obs_output_profiler_info, outputs_mutex, encoders_mutex, first_output, obs_output,
	    encoded = (o->info.flags & (m->kind_wrong ? OBS_OUTPUT_VIDEO : OBS_OUTPUT_ENCODED)) != 0, profiler.ns,
	    profiler.calls, profiler.max_ns)

#undef obs
#undef os_atomic_exchange_long
#undef os_atomic_load_long
#undef obs_context_owner
#undef pthread_mutex_unlock
#undef pthread_mutex_lock

#define PE_MUTANTS 11

static const struct mutant_shape shapes[PE_MUTANTS] = {
	{.cb_unlocked = true}, {.max_ns_loaded = true},   {.ns_reset = true},         {.owner_ignored = true},
	{.kind_wrong = true},  {.skip_first = true},      {.stop_after_first = true}, {.relock_per_entry = true},
	{.wrong_mutex = true}, {.max_ns_after_cb = true}, {.calls_as_ns = true},
};

typedef void (*encoder_cb)(void *param, const struct obs_encoder_profiler_info *info);
typedef void (*output_cb)(void *param, const struct obs_output_profiler_info *info);
typedef void (*encoder_fn)(encoder_cb cb, void *param);
typedef void (*output_fn)(output_cb cb, void *param);

static int64_t name_index(const char *name)
{
	for (int64_t i = 0; i < 4; i++)
		if (name == pe_names[i])
			return i;
	return 9;
}

static int64_t plugin_index(const char *plugin)
{
	if (!plugin)
		return 7;
	for (int64_t i = 0; i < 2; i++)
		if (plugin == pe_modules[i].mod_name)
			return i;
	return 9;
}

/* The slowest call stored in the object the n-th callback reports, as the
 * original walks them. */
static int64_t stored_max_ns(const struct pe_run *run, unsigned n)
{
	if (n >= run->count)
		return -1;
	return run->encoders ? (int64_t)run->encoders[n].profiler_max_ns : (int64_t)run->outputs[n].profiler.max_ns;
}

static void report(void *param, uint64_t serial, const char *name, const char *plugin, bool kind, uint32_t ns,
		   uint32_t calls, uint32_t max_ns)
{
	struct pe_run *run = current_run;
	int64_t ids = name_index(name) | plugin_index(plugin) << 4 | (int64_t)kind << 8 | (int64_t)run->depth << 12 |
		      (int64_t)run->held << 20 | (int64_t)(param == &pe_param) << 24;
	record(run, OP_INFO, (int64_t)serial, ids, (int64_t)ns | (int64_t)calls << 32,
	       (int64_t)max_ns | stored_max_ns(run, run->reported) << 32);
	run->reported++;
}

static void pe_encoder_cb(void *param, const struct obs_encoder_profiler_info *info)
{
	report(param, info->serial, info->name, info->plugin, info->video, info->ns, info->calls, info->max_ns);
}

static void pe_output_cb(void *param, const struct obs_output_profiler_info *info)
{
	report(param, info->serial, info->name, info->plugin, info->encoded, info->ns, info->calls, info->max_ns);
}

static struct obs_context_data *object_context(struct pe_run *run, size_t i)
{
	return run->encoders ? &run->encoders[i].context : &run->outputs[i].context;
}

static void run_script(struct pe_log *log, encoder_fn encoders, output_fn outputs, const struct pe_script *s)
{
	struct pe_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->core = calloc(1, sizeof(struct obs_core));
	run->count = s->count < PE_MAX_OBJECTS ? s->count : PE_MAX_OBJECTS;
	if (!run->core)
		abort();
	size_t slots = run->count ? run->count : 1;
	if (s->list)
		run->outputs = calloc(slots, sizeof(struct obs_output));
	else
		run->encoders = calloc(slots, sizeof(struct obs_encoder));
	if (!run->outputs && !run->encoders)
		abort();

	for (size_t i = 0; i < run->count; i++) {
		const struct pe_object *o = &s->objects[i];
		struct obs_context_data *context = object_context(run, i);
		context->name = pe_names[o->name % 4];
		context->owner = o->owner ? &pe_modules[(o->owner - 1) % 3] : NULL;
		context->next = i + 1 < run->count ? object_context(run, i + 1) : NULL;
		if (s->list) {
			struct obs_output *output = &run->outputs[i];
			output->profiler_serial = o->serial;
			output->info.flags = o->kind_word;
			output->profiler.ns = (long)o->ns;
			output->profiler.calls = (long)o->calls;
			output->profiler.max_ns = (long)o->max_ns;
		} else {
			struct obs_encoder *encoder = &run->encoders[i];
			encoder->profiler_serial = o->serial;
			/* Like obs_encoder_create, which sets info and orig_info from one
			 * obs_encoder_info: the adapter reads orig_info.type (#7016), the
			 * verbatim C info.type. */
			encoder->info.type = (enum obs_encoder_type)o->kind_word;
			encoder->orig_info.type = encoder->info.type;
			encoder->profiler_ns = (long)o->ns;
			encoder->profiler_calls = (long)o->calls;
			encoder->profiler_max_ns = (long)o->max_ns;
		}
	}
	if (run->count) {
		if (s->list)
			run->core->data.first_output = run->outputs;
		else
			run->core->data.first_encoder = run->encoders;
	}

	current_run = run;
	if (s->list)
		outputs(pe_output_cb, &pe_param);
	else
		encoders(pe_encoder_cb, &pe_param);
	current_run = NULL;

	for (size_t i = 0; i < run->count; i++) {
		if (s->list) {
			const struct obs_output *output = &run->outputs[i];
			record(run, OP_STATE, (int64_t)i, (int64_t)output->profiler.ns, (int64_t)output->profiler.calls,
			       (int64_t)output->profiler.max_ns);
		} else {
			const struct obs_encoder *encoder = &run->encoders[i];
			record(run, OP_STATE, (int64_t)i, (int64_t)encoder->profiler_ns,
			       (int64_t)encoder->profiler_calls, (int64_t)encoder->profiler_max_ns);
		}
	}
	record(run, OP_END, run->depth, run->reported, 0, 0);

	free(run->encoders);
	free(run->outputs);
	free(run->core);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct pe_log *x, const struct pe_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < PE_LOG_MAX ? x->count : PE_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct pe_entry *a = &x->entries[i];
		const struct pe_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 4; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(encoder_fn expected_encoders, output_fn expected_outputs, encoder_fn actual_encoders,
			output_fn actual_outputs, const struct pe_script *s)
{
	struct pe_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected_encoders, expected_outputs, s);
	run_script(&logs[1], actual_encoders, actual_outputs, s);
	unsigned result = 0;
	if (logs[0].count > PE_LOG_MAX || logs[1].count > PE_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_profiler_enum_probe(encoder_fn encoders, output_fn outputs, const struct pe_script *script);
unsigned oracle_profiler_enum_mutants(void);
unsigned oracle_profiler_enum_mutant_probe(unsigned index, const struct pe_script *script);
size_t oracle_profiler_enum_script_size(void);
void oracle_profiler_enum_layout(size_t out[16]);

size_t oracle_profiler_enum_script_size(void)
{
	return sizeof(struct pe_script);
}

/* sizeof, alignof and every offset of both info structs. */
void oracle_profiler_enum_layout(size_t out[16])
{
	out[0] = sizeof(struct obs_encoder_profiler_info);
	out[1] = _Alignof(struct obs_encoder_profiler_info);
	out[2] = offsetof(struct obs_encoder_profiler_info, serial);
	out[3] = offsetof(struct obs_encoder_profiler_info, name);
	out[4] = offsetof(struct obs_encoder_profiler_info, plugin);
	out[5] = offsetof(struct obs_encoder_profiler_info, video);
	out[6] = offsetof(struct obs_encoder_profiler_info, ns);
	out[7] = offsetof(struct obs_encoder_profiler_info, calls);
	out[8] = offsetof(struct obs_encoder_profiler_info, max_ns);
	out[9] = sizeof(struct obs_output_profiler_info);
	out[10] = _Alignof(struct obs_output_profiler_info);
	out[11] = offsetof(struct obs_output_profiler_info, serial);
	out[12] = offsetof(struct obs_output_profiler_info, name);
	out[13] = offsetof(struct obs_output_profiler_info, plugin);
	out[14] = offsetof(struct obs_output_profiler_info, encoded);
	out[15] = offsetof(struct obs_output_profiler_info, max_ns);
}

/* The originals against the Rust exports. */
unsigned oracle_profiler_enum_probe(encoder_fn encoders, output_fn outputs, const struct pe_script *script)
{
	return compare(oracle_obs_encoder_profiler_enum, oracle_obs_output_profiler_enum, encoders, outputs, script);
}

unsigned oracle_profiler_enum_mutants(void)
{
	return PE_MUTANTS;
}

/* The originals against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_profiler_enum_mutant_probe(unsigned index, const struct pe_script *script)
{
	if (index >= PE_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_profiler_enum, oracle_obs_output_profiler_enum, mutant_encoders,
				  mutant_outputs, script);
	current_shape = NULL;
	return result;
}
