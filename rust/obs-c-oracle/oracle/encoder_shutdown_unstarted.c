/* Tier 3 (#6193): the unchanged obs_encoder_shutdown_unstarted() of
 * libobs/obs-encoder-shutdown-unstarted.c.h, renamed
 * oracle_obs_encoder_shutdown_unstarted(), against the Rust export.
 *
 * Both run on the same real-layout encoder, through the same recording
 * stand-ins for both mutexes, obs_output_needs_encoders() and
 * obs_encoder_shutdown(); the export reaches them through the production
 * adapter (libobs/obs-encoder-shutdown-unstarted-fields.c.h, compiled here
 * under its own names, the one definition of each step in the oracle
 * library). The original asks the C decisions of oracle/encoder_bind.c.
 * Each stand-in call is logged with its arguments and the encoder's
 * initialized flag and output count at that moment; after the call the log
 * gets the encoder's fields. Planted mutants of the original run through the
 * same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_init_lock.h"
#include "encoder_outputs_owner.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define SU_TLS __declspec(thread)
#else
#define SU_TLS _Thread_local
#endif

#define SU_LOG_MAX 32
#define SU_OUTPUTS 4

enum su_op {
	OP_TRY = 1,
	OP_UNLOCK,
	OP_NEEDS,
	OP_SHUTDOWN,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct su_script {
	/* What each pthread_mutex_trylock() returns. */
	int32_t outputs_result;
	int32_t init_result;
	uint8_t active;
	uint8_t initialized;
	/* The encoder's outputs before the call (at most 3). */
	uint8_t outputs;
	/* Bit i: output i still needs its encoders. */
	uint8_t needs;
	/* Asking output 0 adds one more output (bit 3 of needs says whether it
	 * needs its encoders). */
	uint8_t grow;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 2 its init mutex, 3 its
 * outputs mutex, 10 + i output i, 99 anything else. */
struct su_entry {
	unsigned op;
	unsigned a;
	int64_t b;
	int64_t c;
};

struct su_log {
	unsigned count;
	struct su_entry entries[SU_LOG_MAX];
};

struct su_run {
	struct su_log *log;
	struct obs_encoder *encoder;
	const struct su_script *script;
	/* Stand-in outputs: only their addresses are used. */
	char outputs[SU_OUTPUTS];
	obs_output_t *list[SU_OUTPUTS];
};

static SU_TLS struct su_run *current_run;

static unsigned which(const void *ptr)
{
	struct su_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	if (ptr == &run->encoder->init_mutex)
		return 2;
	if (ptr == &run->encoder->outputs_mutex)
		return 3;
	for (unsigned i = 0; i < SU_OUTPUTS; i++) {
		if (ptr == &run->outputs[i])
			return 10 + i;
	}
	return 99;
}

static int64_t encoder_state(void)
{
	struct obs_encoder *encoder = current_run->encoder;
	return (int64_t)encoder->outputs.num * 10 + (encoder->initialized ? 1 : 0);
}

static void record(unsigned op, const void *a, int64_t b)
{
	struct su_log *log = current_run->log;
	if (log->count < SU_LOG_MAX) {
		struct su_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = b;
		e->c = encoder_state();
	}
	log->count++;
}

/* The stand-ins both sides call. */
int su_trylock(pthread_mutex_t *mutex);
int su_unlock(pthread_mutex_t *mutex);
bool su_needs(const struct obs_output *output);
void su_shutdown(obs_encoder_t *encoder);

int su_trylock(pthread_mutex_t *mutex)
{
	const struct su_script *s = current_run->script;
	int result = mutex == &current_run->encoder->outputs_mutex ? s->outputs_result : s->init_result;
	record(OP_TRY, mutex, result);
	return result;
}

int su_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex, 0);
	return 0;
}

bool su_needs(const struct obs_output *output)
{
	struct su_run *run = current_run;
	unsigned index = which(output) - 10;
	bool needs = index < SU_OUTPUTS && (run->script->needs >> index) & 1;
	record(OP_NEEDS, output, needs);
	if (run->script->grow && index == 0 && run->encoder->outputs.num < SU_OUTPUTS)
		run->encoder->outputs.num++;
	return needs;
}

/* As obs_encoder_shutdown(): the instance goes, initialized stays. */
void su_shutdown(obs_encoder_t *encoder)
{
	record(OP_SHUTDOWN, encoder, 0);
}

/* The production adapter the Rust export calls, under its real names. */
#pragma push_macro("pthread_mutex_trylock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_trylock
#undef pthread_mutex_unlock
#define pthread_mutex_trylock su_trylock
#define pthread_mutex_unlock su_unlock
#define obs_output_needs_encoders su_needs
#define obs_encoder_shutdown su_shutdown
#include "libobs/obs-encoder-shutdown-unstarted-fields.c.h"

/* The original, on the C decisions. */
bool oracle_obs_encoder_bind_locked(int trylock_result);
bool oracle_obs_encoder_bind_shutdown_unstarted(bool initialized, bool needed);
#define obs_encoder_bind_locked oracle_obs_encoder_bind_locked
#define obs_encoder_bind_shutdown_unstarted oracle_obs_encoder_bind_shutdown_unstarted
#define obs_encoder_shutdown_unstarted oracle_obs_encoder_shutdown_unstarted
void oracle_obs_encoder_shutdown_unstarted(obs_encoder_t *encoder);
#include "libobs/obs-encoder-shutdown-unstarted.c.h"
#undef obs_encoder_shutdown_unstarted

/* The Rust owner of the output list locks through the same recorder. */
static const struct oracle_encoder_outputs_hooks outputs_hooks = {NULL, su_unlock, su_trylock};

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool ignore_outputs_try;
	bool ignore_init_try;
	bool init_busy_keeps_outputs;
	bool ignore_active;
	bool no_walk;
	bool walk_all;
	bool count_once;
	bool ignore_initialized;
	bool keep_initialized;
	bool unlock_order_swapped;
};

static SU_TLS const struct mutant_shape *current_shape;

static void mutant_shutdown_unstarted(obs_encoder_t *encoder)
{
	const struct mutant_shape *m = current_shape;

	if (su_trylock(&encoder->outputs_mutex) != 0 && !m->ignore_outputs_try)
		return;
	if (su_trylock(&encoder->init_mutex) != 0 && !m->ignore_init_try) {
		if (!m->init_busy_keeps_outputs)
			su_unlock(&encoder->outputs_mutex);
		return;
	}

	bool needed = !m->ignore_active && os_atomic_load_bool(&encoder->active);
	size_t num = encoder->outputs.num;
	for (size_t i = 0; !m->no_walk && (m->walk_all || !needed) && i < (m->count_once ? num : encoder->outputs.num);
	     i++) {
		bool needs = su_needs(encoder->outputs.array[i]);
		needed = needed || needs;
	}

	if ((m->ignore_initialized || encoder->initialized) && !needed) {
		su_shutdown(encoder);
		if (!m->keep_initialized)
			encoder->initialized = false;
	}

	if (m->unlock_order_swapped) {
		su_unlock(&encoder->outputs_mutex);
		su_unlock(&encoder->init_mutex);
	} else {
		su_unlock(&encoder->init_mutex);
		su_unlock(&encoder->outputs_mutex);
	}
}

#define SU_MUTANTS 10

static const struct mutant_shape shapes[SU_MUTANTS] = {
	{.ignore_outputs_try = true},
	{.ignore_init_try = true},
	{.init_busy_keeps_outputs = true},
	{.ignore_active = true},
	{.no_walk = true},
	{.walk_all = true},
	{.count_once = true},
	{.ignore_initialized = true},
	{.keep_initialized = true},
	{.unlock_order_swapped = true},
};

typedef void (*shutdown_fn)(obs_encoder_t *encoder);

/* The Rust guard of init_mutex locks through the same recorder. */
static const struct oracle_encoder_init_lock_hooks init_hooks = {NULL, su_unlock, su_trylock};

static void run(struct su_log *log, shutdown_fn shutdown, const struct su_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct su_run *state = calloc(1, sizeof(*state));
	if (!encoder || !state)
		abort();
	state->log = log;
	state->encoder = encoder;
	state->script = s;
	current_run = state;
	for (unsigned i = 0; i < SU_OUTPUTS; i++)
		state->list[i] = (obs_output_t *)&state->outputs[i];

	os_atomic_set_bool(&encoder->active, s->active != 0);
	encoder->initialized = s->initialized != 0;
	encoder->outputs.array = state->list;
	encoder->outputs.num = s->outputs < SU_OUTPUTS ? s->outputs : SU_OUTPUTS - 1;
	encoder->outputs.capacity = SU_OUTPUTS;

	oracle_encoder_outputs_set(&outputs_hooks);
	oracle_encoder_init_lock_set(&init_hooks);
	shutdown(encoder);
	oracle_encoder_outputs_set(NULL);
	oracle_encoder_init_lock_set(NULL);

	record(OP_FIELDS, NULL,
	       (os_atomic_load_bool(&encoder->active) ? 100 : 0) + (int64_t)encoder->outputs.num * 10 +
		       (encoder->initialized ? 1 : 0));

	current_run = NULL;
	free(state);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct su_log *x, const struct su_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SU_LOG_MAX ? x->count : SU_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct su_entry *a = &x->entries[i];
		const struct su_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(shutdown_fn expected, shutdown_fn actual, const struct su_script *s)
{
	struct su_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SU_LOG_MAX || logs[1].count > SU_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_shutdown_unstarted_probe(shutdown_fn shutdown, const struct su_script *script);
unsigned oracle_encoder_shutdown_unstarted_mutants(void);
unsigned oracle_encoder_shutdown_unstarted_mutant_probe(unsigned index, const struct su_script *script);

/* The original against `shutdown`, the Rust export. */
unsigned oracle_encoder_shutdown_unstarted_probe(shutdown_fn shutdown, const struct su_script *script)
{
	return compare(oracle_obs_encoder_shutdown_unstarted, shutdown, script);
}

unsigned oracle_encoder_shutdown_unstarted_mutants(void)
{
	return SU_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_shutdown_unstarted_mutant_probe(unsigned index, const struct su_script *script)
{
	if (index >= SU_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_shutdown_unstarted, mutant_shutdown_unstarted, script);
	current_shape = NULL;
	return result;
}

#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_trylock")
