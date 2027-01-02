/* Tier 3 (#6277): the unchanged obs_encoder_stop() of
 * libobs/obs-encoder-stop.c.h, renamed oracle_obs_encoder_stop(), against
 * the Rust export.
 *
 * Both run on the same real-layout encoder and groups, through the same
 * recording stand-ins for the validity checks (obs_object_valid(), whose
 * debug line names the function and the parameter), the mutexes,
 * remove_connection() and
 * obs_encoder_group_actually_destroy(); the export reaches them through the
 * production adapter (libobs/obs-encoder-stop-fields.c.h, compiled here under
 * its own names, the one definition of each step in the oracle library) and
 * erases from the encoder's real callback list through its owner, which locks
 * through the same recorder (oracle/encoder_callbacks.c). The original asks the
 * C decisions of oracle/encoder_lifecycle.c. Each stand-in call is logged
 * with its arguments and the encoder's callback count and group at that
 * moment; after the call the log gets the encoder's callbacks and group and
 * both groups' fields. Planted mutants of the original run through the same
 * probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_callbacks.h"
#include "encoder_group.h"
#include "encoder_init_lock.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ES_TLS __declspec(thread)
#else
#define ES_TLS _Thread_local
#endif

#define ES_LOG_MAX 32
#define ES_CALLBACKS 4

enum es_op {
	OP_VALID = 1,
	OP_LOCK,
	OP_UNLOCK,
	OP_REMOVE,
	OP_DESTROY,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct es_script {
	uint8_t encoder_null;
	uint8_t callback_null;
	/* The encoder's callbacks before the call (at most 3), callback i
	 * with parameter i. */
	uint8_t callbacks;
	/* The parameter stopped (3: one that is not in the list). */
	uint8_t target;
	/* The encoder is in group A. */
	uint8_t group;
	uint8_t destroy_on_stop;
	uint32_t started;
	/* What remove_connection() does besides logging: 0 nothing, 1 the
	 * group's started count goes down (as the real one), 2 the encoder
	 * leaves its group, 3 the encoder moves to group B. */
	uint8_t regroup;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 2 its init mutex, 3 its
 * callbacks mutex, 4 group A or its mutex (its first member), 6 group B or
 * its mutex, 8 the packet callback, 10 + i parameter i, 99 anything else. */
struct es_entry {
	unsigned op;
	unsigned a;
	int64_t b;
	int64_t c;
	int64_t state;
};

struct es_log {
	unsigned count;
	struct es_entry entries[ES_LOG_MAX];
};

struct es_run {
	struct es_log *log;
	struct obs_encoder *encoder;
	struct obs_encoder_group *groups[2];
	const struct es_script *script;
	char params[ES_CALLBACKS];
	struct encoder_callback list[ES_CALLBACKS];
};

static ES_TLS struct es_run *current_run;

static void es_packet(void *param, struct encoder_packet *packet, struct encoder_packet_time *frame_time)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(packet);
	UNUSED_PARAMETER(frame_time);
}

static unsigned which(const void *ptr)
{
	struct es_run *run = current_run;
	union {
		void *obj;
		encoded_callback_t fn;
	} packet = {.fn = es_packet};

	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	if (ptr == &run->encoder->init_mutex)
		return 2;
	if (ptr == &run->encoder->callbacks_mutex)
		return 3;
	for (unsigned g = 0; g < 2; g++) {
		if (ptr == run->groups[g] || ptr == &run->groups[g]->mutex)
			return 4 + g * 2;
	}
	if (ptr == packet.obj)
		return 8;
	for (unsigned i = 0; i < ES_CALLBACKS; i++) {
		if (ptr == &run->params[i])
			return 10 + i;
	}
	return 99;
}

static int64_t encoder_state(void)
{
	struct obs_encoder *encoder = current_run->encoder;
	return (int64_t)encoder->callbacks.num * 100 + which(encoder->encoder_group);
}

static void record(unsigned op, const void *a, int64_t b, int64_t c)
{
	struct es_log *log = current_run->log;
	if (log->count < ES_LOG_MAX) {
		struct es_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = b;
		e->c = c;
		e->state = encoder_state();
	}
	log->count++;
}

/* The stand-ins both sides call. */
bool es_object_valid(const void *obj, const char *f, const char *t);
int es_lock(pthread_mutex_t *mutex);
int es_unlock(pthread_mutex_t *mutex);
void es_destroy_group(obs_encoder_group_t *group);

/* As obs_object_valid(): the debug line's function and parameter names are
 * logged. */
bool es_object_valid(const void *obj, const char *f, const char *t)
{
	int64_t name = strcmp(f, "obs_encoder_stop") == 0 ? 1 : 0;
	int64_t param = strcmp(t, "encoder") == 0 ? 1 : strcmp(t, "new_packet_obj.obj") == 0 ? 2 : 0;
	record(OP_VALID, obj, name, param);
	return obj != NULL;
}

int es_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex, 0, 0);
	return 0;
}

int es_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex, 0, 0);
	return 0;
}

/* As get_callback_idx() of obs-encoder.c.h. */
static inline size_t es_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param)
{
	for (size_t i = 0; i < encoder->callbacks.num; i++) {
		struct encoder_callback *cb = encoder->callbacks.array + i;

		if (cb->new_packet == new_packet && cb->param == param) {
			return i;
		}
	}
	return DARRAY_INVALID;
}

static void es_remove_connection(struct obs_encoder *encoder, bool shutdown)
{
	struct es_run *run = current_run;
	record(OP_REMOVE, encoder, shutdown, 0);
	switch (run->script->regroup) {
	case 1:
		if (encoder->encoder_group)
			encoder->encoder_group->num_encoders_started--;
		break;
	case 2:
		encoder->encoder_group = NULL;
		break;
	case 3:
		encoder->encoder_group = run->groups[1];
		break;
	default:
		break;
	}
}

/* As obs_encoder_group_actually_destroy(): it takes the group with its
 * mutex held; only the call is logged. */
void es_destroy_group(obs_encoder_group_t *group)
{
	record(OP_DESTROY, group, group->num_encoders_started, group->destroy_on_stop);
}

/* The production adapter the Rust export calls, under its real names. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock es_lock
#define pthread_mutex_unlock es_unlock
#define obs_object_valid es_object_valid
#define get_callback_idx es_callback_idx
#define remove_connection es_remove_connection
#define obs_encoder_group_actually_destroy es_destroy_group
#include "libobs/obs-encoder-stop-fields.c.h"

/* The original, on the C decisions. */
bool oracle_obs_encoder_lifecycle_found(size_t idx);
bool oracle_obs_encoder_lifecycle_last(size_t num_callbacks);
bool oracle_obs_encoder_lifecycle_group_idle(uint32_t started);
#define obs_encoder_lifecycle_found oracle_obs_encoder_lifecycle_found
#define obs_encoder_lifecycle_last oracle_obs_encoder_lifecycle_last
#define obs_encoder_lifecycle_group_idle oracle_obs_encoder_lifecycle_group_idle
#define obs_encoder_stop oracle_obs_encoder_stop
void oracle_obs_encoder_stop(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);
#include "libobs/obs-encoder-stop.c.h"
#undef obs_encoder_stop

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool checks_swapped;
	bool skip_callback_check;
	bool locks_swapped;
	bool no_erase;
	bool last_when_not_found;
	bool remove_after_unlock;
	bool group_before_remove;
	bool ignore_destroy_on_stop;
	bool ignore_idle;
	bool unlock_then_destroy;
	bool no_shutdown;
	bool unlock_init_twice;
	bool callbacks_unlocked_late;
};

static ES_TLS const struct mutant_shape *current_shape;

static void mutant_stop(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param)
{
	const struct mutant_shape *m = current_shape;
	union {
		void *obj;
		encoded_callback_t fn;
	} new_packet_obj = {.fn = new_packet};

	if (m->checks_swapped) {
		if (!obs_ptr_valid(new_packet_obj.obj, "obs_encoder_stop"))
			return;
		if (!obs_encoder_valid(encoder, "obs_encoder_stop"))
			return;
	} else {
		if (!obs_encoder_valid(encoder, "obs_encoder_stop"))
			return;
		if (!m->skip_callback_check && !obs_ptr_valid(new_packet_obj.obj, "obs_encoder_stop"))
			return;
	}

	if (m->locks_swapped) {
		es_lock(&encoder->callbacks_mutex);
		es_lock(&encoder->init_mutex);
	} else {
		es_lock(&encoder->init_mutex);
		es_lock(&encoder->callbacks_mutex);
	}

	bool last = false;
	size_t idx = es_callback_idx(encoder, new_packet, param);
	if (idx != DARRAY_INVALID) {
		if (!m->no_erase)
			da_erase(encoder->callbacks, idx);
		last = encoder->callbacks.num == 0;
	} else if (m->last_when_not_found) {
		last = encoder->callbacks.num == 0;
	}

	if (!m->callbacks_unlocked_late)
		es_unlock(&encoder->callbacks_mutex);

	if (last) {
		struct obs_encoder_group *early = encoder->encoder_group;
		if (m->remove_after_unlock) {
			if (m->callbacks_unlocked_late)
				es_unlock(&encoder->callbacks_mutex);
			es_unlock(&encoder->init_mutex);
			es_remove_connection(encoder, !m->no_shutdown);
		} else {
			es_remove_connection(encoder, !m->no_shutdown);
			if (m->callbacks_unlocked_late)
				es_unlock(&encoder->callbacks_mutex);
			es_unlock(&encoder->init_mutex);
		}

		struct obs_encoder_group *group = m->group_before_remove ? early : encoder->encoder_group;
		if (group) {
			es_lock(&group->mutex);
			bool destroy = (m->ignore_destroy_on_stop || group->destroy_on_stop) &&
				       (m->ignore_idle || group->num_encoders_started == 0);
			if (destroy) {
				if (m->unlock_then_destroy)
					es_unlock(&group->mutex);
				es_destroy_group(group);
			} else {
				es_unlock(&group->mutex);
			}
		}

		if (!m->unlock_init_twice)
			return;
	} else if (m->callbacks_unlocked_late) {
		es_unlock(&encoder->callbacks_mutex);
	}

	es_unlock(&encoder->init_mutex);
}

#define ES_MUTANTS 13

static const struct mutant_shape shapes[ES_MUTANTS] = {
	{.checks_swapped = true},
	{.skip_callback_check = true},
	{.locks_swapped = true},
	{.no_erase = true},
	{.last_when_not_found = true},
	{.remove_after_unlock = true},
	{.group_before_remove = true},
	{.ignore_destroy_on_stop = true},
	{.ignore_idle = true},
	{.unlock_then_destroy = true},
	{.no_shutdown = true},
	{.unlock_init_twice = true},
	{.callbacks_unlocked_late = true},
};

typedef void (*stop_fn)(obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);

/* The Rust owners of the callback list and the group lock through the same
 * recorder. */
static const struct oracle_encoder_callbacks_hooks callbacks_hooks = {es_lock, es_unlock};
static const struct oracle_encoder_group_hooks group_hooks = {es_lock, es_unlock};

/* The Rust guard of init_mutex locks through the same recorder. */
static const struct oracle_encoder_init_lock_hooks init_hooks = {es_lock, es_unlock, NULL};

static void run(struct es_log *log, stop_fn stop, const struct es_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct es_run *state = calloc(1, sizeof(*state));
	if (!encoder || !state)
		abort();
	for (unsigned g = 0; g < 2; g++) {
		state->groups[g] = calloc(1, sizeof(*state->groups[g]));
		if (!state->groups[g])
			abort();
	}
	state->log = log;
	state->encoder = encoder;
	state->script = s;
	current_run = state;
	oracle_encoder_callbacks_set(&callbacks_hooks);
	oracle_encoder_init_lock_set(&init_hooks);
	oracle_encoder_group_set(&group_hooks);

	unsigned count = s->callbacks < ES_CALLBACKS ? s->callbacks : ES_CALLBACKS - 1;
	for (unsigned i = 0; i < count; i++) {
		state->list[i].new_packet = es_packet;
		state->list[i].param = &state->params[i];
	}
	encoder->callbacks.array = state->list;
	encoder->callbacks.num = count;
	encoder->callbacks.capacity = ES_CALLBACKS;

	state->groups[0]->destroy_on_stop = s->destroy_on_stop != 0;
	state->groups[0]->num_encoders_started = s->started;
	state->groups[1]->destroy_on_stop = s->destroy_on_stop == 0;
	state->groups[1]->num_encoders_started = s->started + 1;
	encoder->encoder_group = s->group ? state->groups[0] : NULL;

	unsigned target = s->target < ES_CALLBACKS ? s->target : ES_CALLBACKS - 1;
	stop(s->encoder_null ? NULL : encoder, s->callback_null ? NULL : es_packet, &state->params[target]);

	int64_t params = 0;
	for (size_t i = 0; i < encoder->callbacks.num; i++)
		params = params * 10 + which(encoder->callbacks.array[i].param) - 9;
	record(OP_FIELDS, encoder->encoder_group, params,
	       (int64_t)state->groups[0]->num_encoders_started * 1000 + state->groups[1]->num_encoders_started);

	oracle_encoder_callbacks_set(NULL);
	oracle_encoder_init_lock_set(NULL);
	oracle_encoder_group_set(NULL);
	current_run = NULL;
	for (unsigned g = 0; g < 2; g++)
		free(state->groups[g]);
	free(state);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct es_log *x, const struct es_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < ES_LOG_MAX ? x->count : ES_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct es_entry *a = &x->entries[i];
		const struct es_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->state != b->state)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(stop_fn expected, stop_fn actual, const struct es_script *s)
{
	struct es_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > ES_LOG_MAX || logs[1].count > ES_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_stop_probe(stop_fn stop, const struct es_script *script);
unsigned oracle_encoder_stop_mutants(void);
unsigned oracle_encoder_stop_mutant_probe(unsigned index, const struct es_script *script);

/* The original against `stop`, the Rust export. */
unsigned oracle_encoder_stop_probe(stop_fn stop, const struct es_script *script)
{
	return compare(oracle_obs_encoder_stop, stop, script);
}

unsigned oracle_encoder_stop_mutants(void)
{
	return ES_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_stop_mutant_probe(unsigned index, const struct es_script *script)
{
	if (index >= ES_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_stop, mutant_stop, script);
	current_shape = NULL;
	return result;
}

#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
