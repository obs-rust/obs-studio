/* Tier 3: the six exported context lookups of the original extracted
 * obs-context-lookup.c.h (with verbatim obs-context-name-lookup.h) versus the
 * Rust shims, on one recording real-header obs_core fixture, through the
 * real-named private adapters of obs-context-lookup-fields.c.h.
 *
 * The fixture is the core's real tables: obs->data.sources and
 * obs->data.canvases as uthash tables keyed on context.uuid under
 * sources_mutex/canvases_mutex, obs->data.public_sources and
 * obs->data.named_canvases as name tables, and a real main canvas with its own
 * sources list and sources_mutex. Its pool holds six sources (a transition, a
 * scene on the main canvas, an input, a private input, a dying transition and
 * a second input that shares the scene's name) and two canvases (main and
 * second), each in the uuid table and - where a real one would be - in a name
 * table.
 *
 * Traced: every lock/unlock with its mutex, every obs_source_get_ref /
 * obs_canvas_get_ref with the pool entry and its answer ('+' live, '-' dying),
 * and any read or addref outside a lock ('X'), unlock of a mutex not held or
 * of another mutex ('R'), or addref of a context from the wrong pool ('?').
 *
 * Excluded: uninitialized core, NULL query name on a non-empty name list
 * (original C strcmp/HASH_FIND_STR UB; the Rust shims refuse it, and the Tier 1
 * cases cover that), NULL canvas for obs_canvas_get_source_by_name() (original
 * C takes the address of a NULL canvas's mutex, also UB), dead listed contexts
 * and concurrent mutations. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "obs-internal.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define CL_SOURCES 6
#define CL_CANVASES 2
#define CL_MUTEXES 3
#define CL_NAME_BUF 32
#define CL_TRACE 256

/* Requests the fixture state, never mutated by a lookup. */
struct oracle_cl_case {
	uint8_t kind;        /* 0 source uuid, 1 canvas uuid, 2 source name,
			      3 canvas name, 4 canvas source name, 5 transition name */
	uint8_t hash_tables; /* bit 0 public_sources, 1 main canvas sources,
			      2 named_canvases: uthash; else linear list */
	uint8_t omit_public; /* leave obs->data.public_sources empty */
	uint8_t empty;       /* leave every table empty */
	const char *query;   /* the argument; NULL only for the uuid kinds */
	uint8_t unnamed;     /* bit 0: the "fade" transition's name is NULL,
			      bit 1: the "dying" one's, as a private source
			      created without a name keeps it (#6964); both
			      are listed only in the uuid table */
};

/* One lookup through a shim: kind, the canvas it lends (kind 4), the query. */
typedef void *(*cl_candidate)(uint32_t kind, obs_canvas_t *canvas, const char *query);

struct cl_source_seed {
	const char *uuid;
	const char *name;
	uint8_t type;
	uint8_t private;
	uint8_t refs;
	uint8_t in_public;
	uint8_t in_canvas;
};

struct cl_canvas_seed {
	const char *uuid;
	const char *name;
};

static const struct cl_source_seed cl_source_seeds[CL_SOURCES] = {
	/* 0: a private transition, listed only in the uuid table. */
	{"00000000-0000-0000-0000-00000000000a", "fade", OBS_SOURCE_TYPE_TRANSITION, 1, 1, 0, 0},
	/* 1: the main canvas's scene. */
	{"00000000-0000-0000-0000-00000000000b", "scene", OBS_SOURCE_TYPE_SCENE, 0, 1, 0, 1},
	/* 2: a public input. */
	{"00000000-0000-0000-0000-00000000000c", "input", OBS_SOURCE_TYPE_INPUT, 0, 1, 1, 0},
	/* 3: a private input in the public list, which the linear walk skips. */
	{"00000000-0000-0000-0000-00000000000d", "hidden", OBS_SOURCE_TYPE_INPUT, 1, 1, 1, 0},
	/* 4: a transition whose last reference is going away. */
	{"00000000-0000-0000-0000-00000000000e", "dying", OBS_SOURCE_TYPE_TRANSITION, 1, 0, 0, 0},
	/* 5: a second "scene", in the public list rather than the canvas. */
	{"00000000-0000-0000-0000-00000000000f", "scene", OBS_SOURCE_TYPE_INPUT, 0, 2, 1, 0},
};

static const struct cl_canvas_seed cl_canvas_seeds[CL_CANVASES] = {
	{"00000000-0000-0000-0000-0000000000c1", "main"},
	{"00000000-0000-0000-0000-0000000000c2", "second"},
};

/* The fixture state a lookup must not change. */
struct cl_refs {
	long sources[CL_SOURCES];
	long canvases[CL_CANVASES];
};

struct cl_result {
	char trace[CL_TRACE];
	uint32_t tag;
	struct cl_refs refs;
	bool heads_unchanged;
	bool released;
};

static _Thread_local struct obs_core cl_core;
static _Thread_local struct obs_source cl_source_pool[CL_SOURCES];
static _Thread_local struct obs_canvas cl_canvas_pool[CL_CANVASES];
static _Thread_local char cl_source_names[CL_SOURCES][CL_NAME_BUF];
static _Thread_local char cl_canvas_names[CL_CANVASES][CL_NAME_BUF];
static _Thread_local struct cl_refs cl_refs;
static _Thread_local unsigned cl_depth;
static _Thread_local char cl_trace[CL_TRACE];
static _Thread_local size_t cl_trace_len;

static void cl_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

static void cl_event(char value)
{
	if (cl_trace_len + 1 < sizeof(cl_trace)) {
		cl_trace[cl_trace_len++] = value;
		cl_trace[cl_trace_len] = '\0';
	}
}

static struct obs_core *cl_read_core(void)
{
	return &cl_core;
}

/* The mutex a lock/unlock names, CL_MUTEXES for a mutex outside the fixture.
 * The source name table and the uuid table share sources_mutex, and so does a
 * canvas's own list with the main canvas's sources mutex. */
static size_t cl_mutex_id(const pthread_mutex_t *mutex)
{
	if (mutex == &cl_core.data.sources_mutex)
		return 0;
	if (mutex == &cl_core.data.canvases_mutex)
		return 1;
	if (mutex == &cl_canvas_pool[0].sources_mutex)
		return 2;
	return CL_MUTEXES;
}

static int cl_lock(pthread_mutex_t *mutex)
{
	size_t id = cl_mutex_id(mutex);
	if (id == CL_MUTEXES) {
		cl_event('R');
		return pthread_mutex_lock(mutex);
	}
	cl_event('L');
	cl_event((char)('0' + id));
	cl_depth++;
	return pthread_mutex_lock(mutex);
}

static int cl_unlock(pthread_mutex_t *mutex)
{
	size_t id = cl_mutex_id(mutex);
	if (id == CL_MUTEXES || !cl_depth) {
		cl_event('R');
		return 0;
	}
	cl_event('U');
	cl_event((char)('0' + id));
	cl_depth--;
	return pthread_mutex_unlock(mutex);
}

/* 'X' marks any read or addref outside every lock. */
static void cl_check_locked(void)
{
	if (!cl_depth)
		cl_event('X');
}

/* The source index of a pool pointer, CL_SOURCES for anything else. */
static size_t cl_source_index(const struct obs_source *source)
{
	if (source >= &cl_source_pool[0] && source < &cl_source_pool[CL_SOURCES])
		return (size_t)(source - &cl_source_pool[0]);
	return CL_SOURCES;
}

static size_t cl_canvas_index(const struct obs_canvas *canvas)
{
	if (canvas >= &cl_canvas_pool[0] && canvas < &cl_canvas_pool[CL_CANVASES])
		return (size_t)(canvas - &cl_canvas_pool[0]);
	return CL_CANVASES;
}

static uint32_t cl_tag(const void *ptr)
{
	if (!ptr)
		return 0;
	size_t index = cl_source_index((const struct obs_source *)ptr);
	if (index < CL_SOURCES)
		return (uint32_t)(1 + index);
	index = cl_canvas_index((const struct obs_canvas *)ptr);
	if (index < CL_CANVASES)
		return (uint32_t)(0x11 + index);
	return 0xff;
}

/* 'g' and the pool entry, then '+' for a live reference or '-' for a dying
 * one; '?' marks a context from outside the pool. */
static struct obs_source *cl_source_get_ref(struct obs_source *source)
{
	size_t index = cl_source_index(source);
	cl_check_locked();
	if (index == CL_SOURCES) {
		cl_event('?');
		return NULL;
	}
	cl_event('g');
	cl_event('s');
	cl_event((char)('a' + index));
	if (cl_refs.sources[index] == 0) {
		cl_event('-');
		return NULL;
	}
	cl_refs.sources[index]++;
	cl_event('+');
	return source;
}

static struct obs_canvas *cl_canvas_get_ref(struct obs_canvas *canvas)
{
	size_t index = cl_canvas_index(canvas);
	cl_check_locked();
	if (index == CL_CANVASES) {
		cl_event('?');
		return NULL;
	}
	cl_event('g');
	cl_event('c');
	cl_event((char)('a' + index));
	if (cl_refs.canvases[index] == 0) {
		cl_event('-');
		return NULL;
	}
	cl_refs.canvases[index]++;
	cl_event('+');
	return canvas;
}

/* Appends a linear list entry, so the walk order is the seed order. */
static void cl_append(struct obs_context_data **head, struct obs_context_data *item)
{
	item->next = NULL;
	if (!*head) {
		*head = item;
		return;
	}
	struct obs_context_data *tail = *head;
	while (tail->next)
		tail = tail->next;
	tail->next = item;
}

static void cl_arm(const struct oracle_cl_case *c)
{
	struct obs_context_data *sources = NULL;
	struct obs_context_data *public_sources = NULL;
	struct obs_context_data *main_sources = NULL;
	struct obs_context_data *canvases = NULL;
	struct obs_context_data *named_canvases = NULL;

	memset(&cl_core, 0, sizeof(cl_core));
	memset(cl_source_pool, 0, sizeof(cl_source_pool));
	memset(cl_canvas_pool, 0, sizeof(cl_canvas_pool));
	memset(cl_source_names, 0, sizeof(cl_source_names));
	memset(cl_canvas_names, 0, sizeof(cl_canvas_names));
	memset(&cl_refs, 0, sizeof(cl_refs));
	cl_depth = 0;
	cl_trace_len = 0;
	cl_trace[0] = '\0';

	pthread_mutex_init_recursive(&cl_core.data.sources_mutex);
	pthread_mutex_init_recursive(&cl_core.data.canvases_mutex);
	pthread_mutex_init_recursive(&cl_canvas_pool[0].sources_mutex);

	cl_core.data.main_canvas = &cl_canvas_pool[0];

	for (size_t i = 0; i < CL_SOURCES; i++) {
		const struct cl_source_seed *seed = &cl_source_seeds[i];
		struct obs_source *source = &cl_source_pool[i];

		cl_copy(cl_source_names[i], sizeof(cl_source_names[i]), seed->name);
		source->context.name = cl_source_names[i];
		if ((i == 0 && (c->unnamed & 0x1)) || (i == 4 && (c->unnamed & 0x2)))
			source->context.name = NULL;
		source->context.uuid = seed->uuid;
		source->context.private = seed->private != 0;
		source->info.type = (enum obs_source_type)seed->type;
		cl_refs.sources[i] = seed->refs;
		if (c->empty)
			continue;

		HASH_ADD_UUID(sources, uuid, &source->context);
		if (seed->in_public && !c->omit_public) {
			if (c->hash_tables & 0x1)
				HASH_ADD_STR(public_sources, name, &source->context);
			else
				cl_append(&public_sources, &source->context);
		}
		if (seed->in_canvas) {
			if (c->hash_tables & 0x2)
				HASH_ADD_STR(main_sources, name, &source->context);
			else
				cl_append(&main_sources, &source->context);
		}
	}

	for (size_t i = 0; i < CL_CANVASES; i++) {
		const struct cl_canvas_seed *seed = &cl_canvas_seeds[i];
		struct obs_canvas *canvas = &cl_canvas_pool[i];
		cl_refs.canvases[i] = 1;

		cl_copy(cl_canvas_names[i], sizeof(cl_canvas_names[i]), seed->name);
		canvas->context.name = cl_canvas_names[i];
		canvas->context.uuid = seed->uuid;

		if (c->empty)
			continue;

		HASH_ADD_UUID(canvases, uuid, &canvas->context);
		if (c->hash_tables & 0x4)
			HASH_ADD_STR(named_canvases, name, &canvas->context);
		else
			cl_append(&named_canvases, &canvas->context);
	}

	cl_core.data.sources = (struct obs_source *)sources;
	cl_core.data.public_sources = (struct obs_source *)public_sources;
	cl_core.data.canvases = (struct obs_canvas *)canvases;
	cl_core.data.named_canvases = (struct obs_canvas *)named_canvases;
	cl_canvas_pool[0].sources = (struct obs_source *)main_sources;
}

static void cl_disarm(const struct oracle_cl_case *c)
{
	struct obs_context_data *head;

	head = (struct obs_context_data *)cl_core.data.sources;
	if (head)
		HASH_CLEAR(hh_uuid, head);
	head = (struct obs_context_data *)cl_core.data.canvases;
	if (head)
		HASH_CLEAR(hh_uuid, head);
	/* A linear list has no uthash table to free. */
	head = (struct obs_context_data *)cl_core.data.public_sources;
	if (head && (c->hash_tables & 0x1))
		HASH_CLEAR(hh, head);
	head = (struct obs_context_data *)cl_core.data.named_canvases;
	if (head && (c->hash_tables & 0x4))
		HASH_CLEAR(hh, head);
	head = (struct obs_context_data *)cl_canvas_pool[0].sources;
	if (head && (c->hash_tables & 0x2))
		HASH_CLEAR(hh, head);

	cl_core.data.sources = NULL;
	cl_core.data.canvases = NULL;
	cl_core.data.public_sources = NULL;
	cl_core.data.named_canvases = NULL;
	cl_canvas_pool[0].sources = NULL;

	pthread_mutex_destroy(&cl_core.data.sources_mutex);
	pthread_mutex_destroy(&cl_core.data.canvases_mutex);
	pthread_mutex_destroy(&cl_canvas_pool[0].sources_mutex);
}

/* Rename the originals and the adapters so the wrappers below own the real
 * names the Rust shims link against. */
obs_source_t *oracle_obs_get_source_by_name(const char *name);
obs_source_t *oracle_obs_get_source_by_uuid(const char *uuid);
obs_canvas_t *oracle_obs_get_canvas_by_name(const char *name);
obs_canvas_t *oracle_obs_get_canvas_by_uuid(const char *uuid);
obs_source_t *oracle_obs_canvas_get_source_by_name(obs_canvas_t *canvas, const char *name);
obs_source_t *oracle_obs_get_transition_by_name(const char *name);

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock cl_lock
#define pthread_mutex_unlock cl_unlock
#define obs cl_read_core()
#define obs_source_get_ref cl_source_get_ref
#define obs_canvas_get_ref cl_canvas_get_ref
#define obs_get_source_by_name oracle_obs_get_source_by_name
#define obs_get_source_by_uuid oracle_obs_get_source_by_uuid
#define obs_get_canvas_by_name oracle_obs_get_canvas_by_name
#define obs_get_canvas_by_uuid oracle_obs_get_canvas_by_uuid
#define obs_canvas_get_source_by_name oracle_obs_canvas_get_source_by_name
#define obs_get_transition_by_name oracle_obs_get_transition_by_name
#include "obs-context-name-lookup.h"
#include "context-lookup.inc"
#undef obs_get_transition_by_name
#undef obs_canvas_get_source_by_name
#undef obs_get_canvas_by_uuid
#undef obs_get_canvas_by_name
#undef obs_get_source_by_uuid
#undef obs_get_source_by_name

/* Wrap the read adapters so every read checks for a lock. */
#define obs_context_lookup_mutex cl_inner_mutex
#define obs_context_lookup_lock cl_inner_lock
#define obs_context_lookup_unlock cl_inner_unlock
#define obs_context_lookup_find_uuid cl_inner_find_uuid
#define obs_context_lookup_first cl_inner_first
#define obs_context_lookup_has_hash_table cl_inner_has_hash_table
#define obs_context_lookup_hash_find cl_inner_hash_find
#define obs_context_lookup_is_private cl_inner_is_private
#define obs_context_lookup_name cl_inner_name
#define obs_context_lookup_next cl_inner_next
#define obs_context_lookup_is_transition cl_inner_is_transition
#define obs_context_lookup_uuid_next cl_inner_uuid_next
#define obs_context_lookup_addref_safe cl_inner_addref_safe
#define obs_context_lookup_source_addref_safe cl_inner_source_addref_safe
#include "context-lookup-fields.inc"
#undef obs_context_lookup_source_addref_safe
#undef obs_context_lookup_addref_safe
#undef obs_context_lookup_uuid_next
#undef obs_context_lookup_is_transition
#undef obs_context_lookup_next
#undef obs_context_lookup_name
#undef obs_context_lookup_is_private
#undef obs_context_lookup_hash_find
#undef obs_context_lookup_has_hash_table
#undef obs_context_lookup_first
#undef obs_context_lookup_find_uuid
#undef obs_context_lookup_unlock
#undef obs_context_lookup_lock
#undef obs_context_lookup_mutex
#undef obs_canvas_get_ref
#undef obs_source_get_ref
#undef obs
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

void obs_context_lookup_lock(uint32_t kind, obs_canvas_t *canvas);
void obs_context_lookup_lock(uint32_t kind, obs_canvas_t *canvas)
{
	cl_inner_lock(kind, canvas);
}

void obs_context_lookup_unlock(uint32_t kind, obs_canvas_t *canvas);
void obs_context_lookup_unlock(uint32_t kind, obs_canvas_t *canvas)
{
	cl_inner_unlock(kind, canvas);
}

struct obs_context_data *obs_context_lookup_find_uuid(uint32_t kind, const char *uuid);
struct obs_context_data *obs_context_lookup_find_uuid(uint32_t kind, const char *uuid)
{
	cl_check_locked();
	return cl_inner_find_uuid(kind, uuid);
}

struct obs_context_data *obs_context_lookup_first(uint32_t kind, obs_canvas_t *canvas);
struct obs_context_data *obs_context_lookup_first(uint32_t kind, obs_canvas_t *canvas)
{
	cl_check_locked();
	return cl_inner_first(kind, canvas);
}

bool obs_context_lookup_has_hash_table(const struct obs_context_data *first);
bool obs_context_lookup_has_hash_table(const struct obs_context_data *first)
{
	cl_check_locked();
	return cl_inner_has_hash_table(first);
}

struct obs_context_data *obs_context_lookup_hash_find(struct obs_context_data *first, const char *name);
struct obs_context_data *obs_context_lookup_hash_find(struct obs_context_data *first, const char *name)
{
	cl_check_locked();
	return cl_inner_hash_find(first, name);
}

bool obs_context_lookup_is_private(const struct obs_context_data *context);
bool obs_context_lookup_is_private(const struct obs_context_data *context)
{
	cl_check_locked();
	return cl_inner_is_private(context);
}

const char *obs_context_lookup_name(const struct obs_context_data *context);
const char *obs_context_lookup_name(const struct obs_context_data *context)
{
	cl_check_locked();
	return cl_inner_name(context);
}

struct obs_context_data *obs_context_lookup_next(const struct obs_context_data *context);
struct obs_context_data *obs_context_lookup_next(const struct obs_context_data *context)
{
	cl_check_locked();
	return cl_inner_next(context);
}

bool obs_context_lookup_is_transition(const struct obs_source *source);
bool obs_context_lookup_is_transition(const struct obs_source *source)
{
	cl_check_locked();
	return cl_inner_is_transition(source);
}

struct obs_source *obs_context_lookup_uuid_next(const struct obs_source *source);
struct obs_source *obs_context_lookup_uuid_next(const struct obs_source *source)
{
	cl_check_locked();
	return cl_inner_uuid_next(source);
}

struct obs_context_data *obs_context_lookup_addref_safe(uint32_t kind, struct obs_context_data *context);
struct obs_context_data *obs_context_lookup_addref_safe(uint32_t kind, struct obs_context_data *context)
{
	cl_check_locked();
	return cl_inner_addref_safe(kind, context);
}

struct obs_source *obs_context_lookup_source_addref_safe(struct obs_source *source);
struct obs_source *obs_context_lookup_source_addref_safe(struct obs_source *source)
{
	cl_check_locked();
	return cl_inner_source_addref_safe(source);
}

/* The original six, behind the candidate signature. */
static void *cl_original_call(uint32_t kind, obs_canvas_t *canvas, const char *query)
{
	switch (kind) {
	case 0:
		return oracle_obs_get_source_by_uuid(query);
	case 1:
		return oracle_obs_get_canvas_by_uuid(query);
	case 2:
		return oracle_obs_get_source_by_name(query);
	case 3:
		return oracle_obs_get_canvas_by_name(query);
	case 4:
		return oracle_obs_canvas_get_source_by_name(canvas, query);
	default:
		return oracle_obs_get_transition_by_name(query);
	}
}

static void cl_run(cl_candidate candidate, const struct oracle_cl_case *c, struct cl_result *out)
{
	cl_arm(c);

	const void *sources = cl_core.data.sources;
	const void *canvases = cl_core.data.canvases;
	const void *public_sources = cl_core.data.public_sources;
	const void *named_canvases = cl_core.data.named_canvases;
	const void *main_sources = cl_canvas_pool[0].sources;

	void *res = candidate(c->kind % 6, cl_core.data.main_canvas, c->query);

	out->tag = cl_tag(res);
	out->heads_unchanged = sources == cl_core.data.sources && canvases == cl_core.data.canvases &&
			       public_sources == cl_core.data.public_sources &&
			       named_canvases == cl_core.data.named_canvases &&
			       main_sources == cl_canvas_pool[0].sources;
	out->released = cl_depth == 0;
	out->refs = cl_refs;
	memcpy(out->trace, cl_trace, sizeof(out->trace));

	cl_disarm(c);
}

static bool cl_valid(const struct oracle_cl_case *c)
{
	if (!c || c->kind >= 6)
		return false;
	/* A NULL name on a non-empty name list is the original C's UB. */
	if (!c->query && c->kind >= 2)
		return false;
	if (c->unnamed > 0x3)
		return false;
	return true;
}

/* 0: match. 1: traces differ, 2: returned pointer tags differ, 4: final refs
 * or heads differ, 8: a mutex was left held. 0x100: invalid case. */
unsigned oracle_context_lookup_probe(cl_candidate candidate, const struct oracle_cl_case *c);
unsigned oracle_context_lookup_probe(cl_candidate candidate, const struct oracle_cl_case *c)
{
	static _Thread_local struct cl_result original, actual;
	if (!cl_valid(c))
		return 0x100;
	cl_run(cl_original_call, c, &original);
	cl_run(candidate, c, &actual);
	unsigned diff = 0;
	if (strcmp(original.trace, actual.trace) != 0)
		diff |= 1;
	if (original.tag != actual.tag)
		diff |= 2;
	if (memcmp(&original.refs, &actual.refs, sizeof(original.refs)) != 0 || !original.heads_unchanged ||
	    !actual.heads_unchanged)
		diff |= 4;
	if (!original.released || !actual.released)
		diff |= 8;
	return diff;
}

/* Runs the original C on `c`, returning its result tag and writing its trace. */
uint32_t oracle_context_lookup_original(const struct oracle_cl_case *c, char *trace, size_t trace_size);
uint32_t oracle_context_lookup_original(const struct oracle_cl_case *c, char *trace, size_t trace_size)
{
	static _Thread_local struct cl_result result;
	if (!cl_valid(c))
		return 0xfe;
	cl_run(cl_original_call, c, &result);
	cl_copy(trace, trace_size, result.trace);
	return result.released ? result.tag : 0xfd;
}

/* Exercises every real adapter against the real obs_core/obs_context_data
 * fields, including the kind switch that selects each table. Returns the step
 * number of the first check that failed, 0 when all of them passed, so the
 * parity test names the field that broke. */
static unsigned cl_adapter_fail;

static void cl_expect(unsigned step, bool ok)
{
	if (!ok && !cl_adapter_fail)
		cl_adapter_fail = step;
}

unsigned oracle_context_lookup_adapters(void);
unsigned oracle_context_lookup_adapters(void)
{
	struct oracle_cl_case c = {0, 0, 0, 0, NULL};

	cl_adapter_fail = 0;
	cl_arm(&c);
	struct obs_source *pool = cl_source_pool;

	/* The vendored uthash appends, so the app-order head is the first context
	 * added and the chain runs forwards from there; next() is the name list's
	 * own link, which only the linear public list below fills in. A source is
	 * not an obs_context_data, so the pool is indexed as sources. */
	obs_context_lookup_lock(0, NULL);
	cl_expect(1, cl_depth == 1);
	cl_expect(2, obs_context_lookup_first(0, NULL) == &pool[0].context);
	cl_expect(3, !obs_context_lookup_has_hash_table(&pool[5].context));
	const char *name = obs_context_lookup_name(&pool[1].context);
	cl_expect(4, name != NULL && strcmp(name, "scene") == 0);
	cl_expect(6, obs_context_lookup_uuid_next(&pool[0]) == &pool[1]);
	cl_expect(7, obs_context_lookup_uuid_next(&pool[5]) == NULL);
	cl_expect(8, obs_context_lookup_next(&pool[0].context) == NULL);
	cl_expect(9, obs_context_lookup_is_transition(&pool[0]));
	cl_expect(10, !obs_context_lookup_is_transition(&pool[1]));
	cl_expect(11, obs_context_lookup_is_private(&pool[0].context));
	cl_expect(12, !obs_context_lookup_is_private(&pool[1].context));

	struct obs_context_data *found = obs_context_lookup_find_uuid(0, cl_source_seeds[4].uuid);
	cl_expect(13, found == &pool[4].context);

	cl_expect(26, obs_context_lookup_addref_safe(0, &pool[1].context) == &pool[1].context);
	/* The dying transition refuses the reference, and the adapter returns that
	 * NULL for the lookup to return (#6486). */
	cl_expect(27, obs_context_lookup_addref_safe(0, found) == NULL);
	obs_context_lookup_source_addref_safe(&pool[3]);
	cl_expect(14, cl_refs.sources[1] == 2);
	cl_expect(15, cl_refs.sources[3] == 2);
	obs_context_lookup_unlock(0, NULL);
	cl_expect(16, cl_depth == 0);

	obs_context_lookup_lock(1, NULL);
	found = obs_context_lookup_find_uuid(1, cl_canvas_seeds[1].uuid);
	cl_expect(17, found == &cl_canvas_pool[1].context);
	cl_expect(18, obs_context_lookup_first(1, NULL) == &cl_canvas_pool[0].context);
	cl_expect(28, obs_context_lookup_addref_safe(1, found) == found);
	cl_expect(19, cl_refs.canvases[1] == 2);
	obs_context_lookup_unlock(1, NULL);

	obs_context_lookup_lock(2, NULL);
	cl_expect(20, obs_context_lookup_first(2, NULL) == &pool[2].context);
	cl_expect(21, !obs_context_lookup_has_hash_table(&pool[2].context));
	cl_expect(22, obs_context_lookup_next(&pool[2].context) == &pool[3].context);
	obs_context_lookup_unlock(2, NULL);

	obs_context_lookup_lock(3, NULL);
	cl_expect(23, obs_context_lookup_first(3, NULL) == &pool[1].context);
	obs_context_lookup_unlock(3, NULL);

	obs_context_lookup_lock(4, NULL);
	cl_expect(24, obs_context_lookup_first(4, NULL) == &cl_canvas_pool[0].context);
	obs_context_lookup_unlock(4, NULL);

	obs_context_lookup_lock(5, cl_core.data.main_canvas);
	cl_expect(25, obs_context_lookup_first(5, cl_core.data.main_canvas) == &pool[1].context);
	obs_context_lookup_unlock(5, cl_core.data.main_canvas);

	cl_disarm(&c);
	return cl_adapter_fail;
}
