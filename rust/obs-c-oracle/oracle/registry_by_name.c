/* Tier 3: original extracted obs_get_output_by_name(),
 * obs_get_encoder_by_name() and obs_get_service_by_name() (with verbatim
 * obs-context-name-lookup.h) versus the Rust shims on one recording
 * real-header obs_core fixture, through the real-named private adapters of
 * obs-registry-by-name-fields.c.h.
 *
 * The fixture core holds an independent list for each of the three kinds
 * (outputs, encoders, services), each with its own mutex and pool of
 * obs_context_data entries carrying names, privacy flags and reference counts.
 * Both linear linked-list lookup and uthash (hh.tbl != NULL) lookup are
 * exercised. Traced: every lock/unlock with its kind, every addref_safe
 * (obs_*_get_ref) with its answer ('+' live, '-' dying), and any read or
 * addref outside the kind's lock ('X'), wrong mutex/unbalanced unlock ('R'),
 * or wrong-kind context ('?').
 *
 * Excluded: uninitialized core, NULL query name on non-empty public or hashed
 * lists (original C strcmp/HASH_FIND_STR UB), dead listed contexts and
 * concurrent mutations. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "obs-internal.h"
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define RBN_KINDS 3
#define RBN_LIST 8
#define RBN_NAME_BUF 32
#define RBN_TRACE 256

struct oracle_rbn_case {
	const char *const *names;
	const uint8_t *privates;
	const uint8_t *refs;
	size_t count;
	uint8_t kind;
	uint8_t use_hash;
	const char *query_name;
};

typedef void *(*rbn_fn)(const char *);

struct rbn_state {
	struct obs_context_data pool[RBN_KINDS][RBN_LIST];
	long refs[RBN_KINDS][RBN_LIST];
};

static _Thread_local struct obs_core rbn_core;
static _Thread_local struct rbn_state rbn;
static _Thread_local char rbn_names[RBN_KINDS][RBN_LIST][RBN_NAME_BUF];
static _Thread_local unsigned rbn_depth[RBN_KINDS];
static _Thread_local char rbn_trace[RBN_TRACE];
static _Thread_local size_t rbn_trace_len;

static void rbn_copy(char *out, size_t size, const char *text)
{
	if (!size)
		return;
	size_t n = strlen(text);
	if (n >= size)
		n = size - 1;
	memcpy(out, text, n);
	out[n] = '\0';
}

static void rbn_event(char value)
{
	if (rbn_trace_len + 1 < sizeof(rbn_trace)) {
		rbn_trace[rbn_trace_len++] = value;
		rbn_trace[rbn_trace_len] = '\0';
	}
}

static void rbn_event3(char what, size_t kind, size_t index)
{
	rbn_event(what);
	rbn_event((char)('0' + kind));
	rbn_event((char)('a' + index));
}

static struct obs_core *rbn_read_core(void)
{
	return &rbn_core;
}

static pthread_mutex_t *rbn_mutex(size_t kind)
{
	switch (kind) {
	case 0:
		return &rbn_core.data.outputs_mutex;
	case 1:
		return &rbn_core.data.encoders_mutex;
	default:
		return &rbn_core.data.services_mutex;
	}
}

static struct obs_context_data **rbn_head(size_t kind)
{
	switch (kind) {
	case 0:
		return (struct obs_context_data **)&rbn_core.data.first_output;
	case 1:
		return (struct obs_context_data **)&rbn_core.data.first_encoder;
	default:
		return (struct obs_context_data **)&rbn_core.data.first_service;
	}
}

static size_t rbn_mutex_kind(const pthread_mutex_t *mutex)
{
	for (size_t kind = 0; kind < RBN_KINDS; kind++) {
		if (mutex == rbn_mutex(kind))
			return kind;
	}
	return RBN_KINDS;
}

/* 'L' and the kind locks; 'R' marks another mutex. */
static int rbn_lock(pthread_mutex_t *mutex)
{
	size_t kind = rbn_mutex_kind(mutex);
	if (kind == RBN_KINDS) {
		rbn_event('R');
		return pthread_mutex_lock(mutex);
	}
	rbn_event('L');
	rbn_event((char)('0' + kind));
	int result = pthread_mutex_lock(mutex);
	rbn_depth[kind]++;
	return result;
}

/* 'U' and the kind unlocks; 'R' marks an unlock without a hold or of another
 * mutex. */
static int rbn_unlock(pthread_mutex_t *mutex)
{
	size_t kind = rbn_mutex_kind(mutex);
	if (kind == RBN_KINDS || !rbn_depth[kind]) {
		rbn_event('R');
		return 0;
	}
	rbn_event('U');
	rbn_event((char)('0' + kind));
	rbn_depth[kind]--;
	return pthread_mutex_unlock(mutex);
}

/* 'X' marks a list read or addref outside the kind's lock. */
static void rbn_check_locked(size_t kind)
{
	if (kind >= RBN_KINDS || !rbn_depth[kind])
		rbn_event('X');
}

/* The kind and index of a pool context; RBN_KINDS for none. */
static size_t rbn_find(const struct obs_context_data *context, size_t *index)
{
	for (size_t kind = 0; kind < RBN_KINDS; kind++) {
		if (context >= &rbn.pool[kind][0] && context < &rbn.pool[kind][RBN_LIST]) {
			*index = (size_t)(context - &rbn.pool[kind][0]);
			return kind;
		}
	}
	*index = 0;
	return RBN_KINDS;
}

static uint32_t rbn_result_tag(const void *ptr)
{
	if (!ptr)
		return 0;
	size_t index = 0;
	size_t kind = rbn_find((const struct obs_context_data *)ptr, &index);
	if (kind == RBN_KINDS)
		return 0xff;
	return (uint32_t)(1 + kind * RBN_LIST + index);
}

/* 'g', the context, then '+' for a live promotion or '-' for a dying entry;
 * '?' marks a context from the wrong kind or outside the pool. */
static struct obs_context_data *rbn_get_ref(size_t want, struct obs_context_data *context)
{
	size_t index = 0;
	size_t kind = rbn_find(context, &index);
	rbn_check_locked(kind);
	if (kind != want) {
		rbn_event('?');
		return NULL;
	}
	rbn_event3('g', kind, index);
	if (rbn.refs[kind][index] == 0) {
		rbn_event('-');
		return NULL;
	}
	rbn.refs[kind][index]++;
	rbn_event('+');
	return context;
}

static obs_output_t *rbn_output_get_ref(obs_output_t *output)
{
	return (obs_output_t *)rbn_get_ref(0, (struct obs_context_data *)output);
}

static obs_encoder_t *rbn_encoder_get_ref(obs_encoder_t *encoder)
{
	return (obs_encoder_t *)rbn_get_ref(1, (struct obs_context_data *)encoder);
}

static obs_service_t *rbn_service_get_ref(obs_service_t *service)
{
	return (obs_service_t *)rbn_get_ref(2, (struct obs_context_data *)service);
}

obs_output_t *oracle_obs_get_output_by_name(const char *name);
obs_encoder_t *oracle_obs_get_encoder_by_name(const char *name);
obs_service_t *oracle_obs_get_service_by_name(const char *name);

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock rbn_lock
#define pthread_mutex_unlock rbn_unlock
#define obs rbn_read_core()
#define obs_output_get_ref rbn_output_get_ref
#define obs_encoder_get_ref rbn_encoder_get_ref
#define obs_service_get_ref rbn_service_get_ref
#define obs_get_output_by_name oracle_obs_get_output_by_name
#define obs_get_encoder_by_name oracle_obs_get_encoder_by_name
#define obs_get_service_by_name oracle_obs_get_service_by_name
#include "obs-context-name-lookup.h"
#include "registry-by-name.inc"
#undef obs_get_service_by_name
#undef obs_get_encoder_by_name
#undef obs_get_output_by_name
/* Wrap the read adapters below so every read checks the kind's lock. */
#define obs_registry_by_name_first rbn_inner_first
#define obs_registry_by_name_has_hash_table rbn_inner_has_hash_table
#define obs_registry_by_name_hash_find rbn_inner_hash_find
#define obs_registry_by_name_is_private rbn_inner_is_private
#define obs_registry_by_name_name rbn_inner_name
#define obs_registry_by_name_next rbn_inner_next
#include "registry-by-name-fields.inc"
#undef obs_registry_by_name_next
#undef obs_registry_by_name_name
#undef obs_registry_by_name_is_private
#undef obs_registry_by_name_hash_find
#undef obs_registry_by_name_has_hash_table
#undef obs_registry_by_name_first
#undef obs_service_get_ref
#undef obs_encoder_get_ref
#undef obs_output_get_ref
#undef obs
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

struct obs_context_data *obs_registry_by_name_first(uint32_t kind);
struct obs_context_data *obs_registry_by_name_first(uint32_t kind)
{
	rbn_check_locked(kind);
	return rbn_inner_first(kind);
}

bool obs_registry_by_name_has_hash_table(const struct obs_context_data *first);
bool obs_registry_by_name_has_hash_table(const struct obs_context_data *first)
{
	size_t index = 0;
	rbn_check_locked(rbn_find(first, &index));
	return rbn_inner_has_hash_table(first);
}

struct obs_context_data *obs_registry_by_name_hash_find(struct obs_context_data *first, const char *name);
struct obs_context_data *obs_registry_by_name_hash_find(struct obs_context_data *first, const char *name)
{
	size_t index = 0;
	rbn_check_locked(rbn_find(first, &index));
	return rbn_inner_hash_find(first, name);
}

bool obs_registry_by_name_is_private(const struct obs_context_data *context);
bool obs_registry_by_name_is_private(const struct obs_context_data *context)
{
	size_t index = 0;
	rbn_check_locked(rbn_find(context, &index));
	return rbn_inner_is_private(context);
}

const char *obs_registry_by_name_name(const struct obs_context_data *context);
const char *obs_registry_by_name_name(const struct obs_context_data *context)
{
	size_t index = 0;
	rbn_check_locked(rbn_find(context, &index));
	return rbn_inner_name(context);
}

struct obs_context_data *obs_registry_by_name_next(const struct obs_context_data *context);
struct obs_context_data *obs_registry_by_name_next(const struct obs_context_data *context)
{
	size_t index = 0;
	rbn_check_locked(rbn_find(context, &index));
	return rbn_inner_next(context);
}

static void rbn_arm(const struct oracle_rbn_case *c, struct obs_context_data *expected_heads[RBN_KINDS])
{
	memset(&rbn_core, 0, sizeof(rbn_core));
	memset(&rbn, 0, sizeof(rbn));
	memset(rbn.pool, 0x5a, sizeof(rbn.pool));
	memset(rbn_names, 0, sizeof(rbn_names));

	for (size_t kind = 0; kind < RBN_KINDS; kind++) {
		pthread_mutex_init_recursive(rbn_mutex(kind));
		rbn_depth[kind] = 0;
		*rbn_head(kind) = NULL;
		for (size_t i = 0; i < RBN_LIST; i++) {
			memset(&rbn.pool[kind][i].hh, 0, sizeof(rbn.pool[kind][i].hh));
			rbn.pool[kind][i].next = NULL;
			rbn.pool[kind][i].name = NULL;
			rbn.pool[kind][i].private = false;
		}
		if (c->use_hash) {
			for (size_t i = 0; i < c->count; i++) {
				rbn_copy(rbn_names[kind][i], sizeof(rbn_names[kind][i]), c->names[i]);
				rbn.pool[kind][i].name = rbn_names[kind][i];
				rbn.pool[kind][i].private = c->privates[i] != 0;
				rbn.refs[kind][i] = c->refs[i];
				struct obs_context_data *dup = NULL;
				HASH_FIND_STR(*rbn_head(kind), rbn.pool[kind][i].name, dup);
				if (!dup) {
					struct obs_context_data *item = &rbn.pool[kind][i];
					HASH_ADD_STR(*rbn_head(kind), name, item);
				}
			}
		} else {
			*rbn_head(kind) = c->count ? &rbn.pool[kind][0] : NULL;
			for (size_t i = 0; i < c->count; i++) {
				rbn_copy(rbn_names[kind][i], sizeof(rbn_names[kind][i]), c->names[i]);
				rbn.pool[kind][i].name = rbn_names[kind][i];
				rbn.pool[kind][i].private = c->privates[i] != 0;
				rbn.pool[kind][i].next = i + 1 < c->count ? &rbn.pool[kind][i + 1] : NULL;
				rbn.refs[kind][i] = c->refs[i];
			}
		}
		expected_heads[kind] = *rbn_head(kind);
	}
	rbn_trace_len = 0;
	rbn_trace[0] = '\0';
}

static void rbn_disarm(bool use_hash)
{
	for (size_t kind = 0; kind < RBN_KINDS; kind++) {
		if (use_hash && *rbn_head(kind)) {
			struct obs_context_data *head = *rbn_head(kind);
			HASH_CLEAR(hh, head);
			*rbn_head(kind) = NULL;
		}
		pthread_mutex_destroy(rbn_mutex(kind));
	}
}

struct rbn_result {
	char trace[RBN_TRACE];
	uint32_t result_tag;
	struct rbn_state state;
	bool heads_unchanged;
	bool released;
};

static void rbn_run(const rbn_fn candidates[RBN_KINDS], const struct oracle_rbn_case *c, struct rbn_result *out)
{
	struct obs_context_data *expected_heads[RBN_KINDS];
	rbn_arm(c, expected_heads);
	void *res = candidates[c->kind % RBN_KINDS](c->query_name);
	out->result_tag = rbn_result_tag(res);
	out->heads_unchanged = true;
	for (size_t kind = 0; kind < RBN_KINDS; kind++) {
		if (*rbn_head(kind) != expected_heads[kind])
			out->heads_unchanged = false;
	}
	out->released = !rbn_depth[0] && !rbn_depth[1] && !rbn_depth[2];
	memcpy(out->trace, rbn_trace, sizeof(out->trace));

	/* Release uthash allocations and zero hh handles before snapshotting
	 * state so memcmp does not depend on heap addresses. */
	if (c->use_hash) {
		for (size_t kind = 0; kind < RBN_KINDS; kind++) {
			if (*rbn_head(kind)) {
				struct obs_context_data *head = *rbn_head(kind);
				HASH_CLEAR(hh, head);
				*rbn_head(kind) = NULL;
			}
			for (size_t i = 0; i < RBN_LIST; i++)
				memset(&rbn.pool[kind][i].hh, 0, sizeof(rbn.pool[kind][i].hh));
		}
	}
	memcpy(&out->state, &rbn, sizeof(rbn));
	rbn_disarm(false);
}

static const rbn_fn rbn_originals[RBN_KINDS] = {
	(rbn_fn)oracle_obs_get_output_by_name,
	(rbn_fn)oracle_obs_get_encoder_by_name,
	(rbn_fn)oracle_obs_get_service_by_name,
};

static bool rbn_valid(const struct oracle_rbn_case *c)
{
	if (!c || c->count > RBN_LIST || c->kind >= RBN_KINDS)
		return false;
	if (c->count > 0 && (!c->names || !c->privates || !c->refs))
		return false;
	for (size_t i = 0; i < c->count; i++) {
		if (!c->names[i])
			return false;
	}
	return true;
}

/* 0: match. 1: traces differ, 2: returned pointer tags differ, 4: final state
 * or heads differ, 8: a mutex was left held. 0x100: invalid case. */
unsigned oracle_registry_by_name_probe(const rbn_fn candidates[RBN_KINDS], const struct oracle_rbn_case *c);
unsigned oracle_registry_by_name_probe(const rbn_fn candidates[RBN_KINDS], const struct oracle_rbn_case *c)
{
	static _Thread_local struct rbn_result original, actual;
	if (!rbn_valid(c))
		return 0x100;
	rbn_run(rbn_originals, c, &original);
	rbn_run(candidates, c, &actual);
	unsigned diff = 0;
	if (strcmp(original.trace, actual.trace) != 0)
		diff |= 1;
	if (original.result_tag != actual.result_tag)
		diff |= 2;
	if (memcmp(&original.state, &actual.state, sizeof(original.state)) != 0 || !original.heads_unchanged ||
	    !actual.heads_unchanged)
		diff |= 4;
	if (!original.released || !actual.released)
		diff |= 8;
	return diff;
}

/* Runs the original C on `c`, returning its result tag and writing its trace. */
uint32_t oracle_registry_by_name_original(const struct oracle_rbn_case *c, char *trace, size_t trace_size);
uint32_t oracle_registry_by_name_original(const struct oracle_rbn_case *c, char *trace, size_t trace_size)
{
	static _Thread_local struct rbn_result result;
	if (!rbn_valid(c))
		return 0xfe;
	rbn_run(rbn_originals, c, &result);
	rbn_copy(trace, trace_size, result.trace);
	return result.released ? result.result_tag : 0xfd;
}

/* Exercises every real adapter against real obs_core/obs_context_data fields. */
bool oracle_registry_by_name_adapters(void);
bool oracle_registry_by_name_adapters(void)
{
	static const char *const names[] = {"first", "second", "third"};
	static const uint8_t privates[] = {1, 0, 0};
	static const uint8_t refs[] = {1, 0, 2};
	struct oracle_rbn_case c = {names, privates, refs, 3, 0, 0, "third"};
	struct obs_context_data *expected_heads[RBN_KINDS];
	bool ok = true;

	for (uint32_t kind = 0; kind < RBN_KINDS; kind++) {
		rbn_arm(&c, expected_heads);
		struct obs_context_data *pool = rbn.pool[kind];
		obs_registry_by_name_lock(kind);
		ok = ok && rbn_depth[kind] == 1 && obs_registry_by_name_first(kind) == &pool[0] &&
		     !obs_registry_by_name_has_hash_table(&pool[0]) && obs_registry_by_name_is_private(&pool[0]) &&
		     !obs_registry_by_name_is_private(&pool[1]) &&
		     strcmp(obs_registry_by_name_name(&pool[1]), "second") == 0 &&
		     obs_registry_by_name_next(&pool[0]) == &pool[1] && obs_registry_by_name_next(&pool[2]) == NULL;
		/* The dying entry refuses the reference and the adapter returns that
		 * NULL; the live one returns itself (#6486). */
		struct obs_context_data *dying = obs_registry_by_name_addref_safe(kind, &pool[1]);
		struct obs_context_data *live = obs_registry_by_name_addref_safe(kind, &pool[2]);
		ok = ok && dying == NULL && live == &pool[2] && rbn.refs[kind][1] == 0 && rbn.refs[kind][2] == 3;
		obs_registry_by_name_unlock(kind);
		ok = ok && rbn_depth[kind] == 0;
		char expected[] = "L?g?b-g?c+U?";
		for (size_t i = 0; i < sizeof(expected); i++) {
			if (expected[i] == '?')
				expected[i] = (char)('0' + kind);
		}
		ok = ok && strcmp(rbn_trace, expected) == 0;
		rbn_disarm(false);
	}

	/* Hash-table path adapters. */
	c.use_hash = 1;
	for (uint32_t kind = 0; kind < RBN_KINDS; kind++) {
		rbn_arm(&c, expected_heads);
		struct obs_context_data *pool = rbn.pool[kind];
		obs_registry_by_name_lock(kind);
		struct obs_context_data *head = obs_registry_by_name_first(kind);
		ok = ok && head == &pool[0] && obs_registry_by_name_has_hash_table(head) &&
		     obs_registry_by_name_hash_find(head, "second") == &pool[1] &&
		     obs_registry_by_name_hash_find(head, "absent") == NULL;
		obs_registry_by_name_unlock(kind);
		rbn_disarm(true);
	}
	return ok;
}
