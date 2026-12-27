/* Tier 3 (#6242): the unchanged obs_output_start() of
 * libobs/obs-output-start-entry.c.h, renamed oracle_*, against the Rust
 * export.
 *
 * Both run on the same real-layout output: with or without plugin data,
 * starting or not, a delay active or not, any flags and delay seconds, with
 * or without a service, and a NULL output. The export reaches it through the
 * production adapter (libobs/obs-output-start-entry-fields.c.h, compiled
 * here under its own names, the one definition of each step in the oracle
 * library). delay_active() is obs-output.c.h's, copied. The original's gates
 * are the C oracle_obs_output_start_service() of oracle/output_start.c and
 * oracle_obs_output_raw_audio_delay_on() of oracle/output_raw_audio.c, so the
 * whole original is C. obs_service_can_try_to_connect(),
 * obs_service_initialize(), obs_output_delay_start_checked(),
 * obs_output_actual_start_checked(), do_output_signal() and the video reset
 * lock/unlock are recording stand-ins shared by both: each records what it
 * is called with and answers what the script says. Every log line goes
 * through a recording log handler, with its level and formatted text; after
 * the call the log gets the result and the starting and delay_active state.
 * Planted mutants of the original run through the same probe. No intentional
 * differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SS_TLS __declspec(thread)
#else
#define SS_TLS _Thread_local
#endif

#define SS_LOG_MAX 8

enum ss_op {
	OP_LOG = 1,
	OP_CAN_CONNECT,
	OP_INITIALIZE,
	OP_DELAY_START,
	OP_ACTUAL_START,
	OP_SIGNAL,
	OP_STATE,
	OP_RESET_LOCK,
	OP_RESET_UNLOCK,
};

/* The call as the Rust test passes it. */
struct ss_script {
	uint8_t null;
	uint8_t data;
	uint8_t starting;
	uint8_t delay_active;
	/* The output has a service. */
	uint8_t service;
	/* What the stand-ins answer. */
	uint8_t can_connect;
	uint8_t initializes;
	uint8_t delay_starts;
	uint8_t actual_starts;
	uint8_t spare[3];
	uint32_t flags;
	uint32_t delay_sec;
};

struct ss_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct ss_log {
	unsigned count;
	struct ss_entry entries[SS_LOG_MAX];
};

struct ss_run {
	struct ss_log *log;
	const struct ss_script *script;
	struct obs_output *output;
	/* A stand-in service object: only its address is passed on. */
	char service;
};

static SS_TLS struct ss_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct ss_log *log = current_run->log;
	if (log->count < SS_LOG_MAX) {
		struct ss_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

static int64_t text_hash(const char *text)
{
	uint64_t hash = UINT64_C(1469598103934665603);
	for (; *text; text++) {
		hash ^= (unsigned char)*text;
		hash *= UINT64_C(1099511628211);
	}
	return (int64_t)(hash >> 1);
}

#if defined(__GNUC__) || defined(__clang__)
static void ss_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void ss_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	/* The original is renamed oracle_*, so its __func__ is too: drop the
	 * prefix to compare the name the C logs in libobs. */
	char *found;
	while ((found = strstr(text, "oracle_")) != NULL)
		memmove(found, found + 7, strlen(found + 7) + 1);
	if (current_run)
		record(OP_LOG, level, text_hash(text));
}

/* The unity-local helper of obs-output.c.h, copied. */
static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

/* Which service a stand-in was given: 0 NULL, 1 the output's, 2 another. */
static int64_t which_service(const obs_service_t *service)
{
	if (!service)
		return 0;
	return service == (const obs_service_t *)&current_run->service ? 1 : 2;
}

/* obs_service_can_try_to_connect(), recorded for both sides. */
static bool ss_can_connect(const obs_service_t *service)
{
	record(OP_CAN_CONNECT, which_service(service), 0);
	return current_run->script->can_connect != 0;
}

/* obs_service_initialize(), recorded for both sides. */
static bool ss_initialize(obs_service_t *service, obs_output_t *output)
{
	record(OP_INITIALIZE, which_service(service), output == current_run->output);
	return current_run->script->initializes != 0;
}

/* obs_output_delay_start() and its checked variant, recorded for both sides. */
static bool ss_delay_start(obs_output_t *output)
{
	record(OP_DELAY_START, output == current_run->output, 0);
	return current_run->script->delay_starts != 0;
}

/* obs_output_actual_start_checked(), recorded for both sides. */
static bool ss_actual_start(obs_output_t *output)
{
	record(OP_ACTUAL_START, output == current_run->output, 0);
	return current_run->script->actual_starts != 0;
}

/* do_output_signal(), recorded for both sides. */
static void ss_signal(struct obs_output *output, const char *signal)
{
	record(OP_SIGNAL, output == current_run->output, text_hash(signal));
}

void ss_reset_lock(void);
void ss_reset_unlock(void);

/* obs_video_reset_lock/unlock(), recorded for both sides. */
void ss_reset_lock(void)
{
	if (current_run)
		record(OP_RESET_LOCK, 0, 0);
}

void ss_reset_unlock(void)
{
	if (current_run)
		record(OP_RESET_UNLOCK, 0, 0);
}

/* The production adapter the Rust export calls, under its real names. */
#define obs_video_reset_lock ss_reset_lock
#define obs_video_reset_unlock ss_reset_unlock
#define obs_service_can_try_to_connect ss_can_connect
#define obs_service_initialize ss_initialize
#define obs_output_delay_start ss_delay_start
#define obs_output_delay_start_checked ss_delay_start
#define obs_output_actual_start_checked ss_actual_start
#define obs_output_actual_start ss_actual_start
#define do_output_signal ss_signal
#include "libobs/obs-output-start-entry-fields.c.h"

/* The original, with the C gates of oracle/output_start.c and
 * oracle/output_raw_audio.c. */
bool oracle_obs_output_start_service(uint32_t flags);
bool oracle_obs_output_raw_audio_delay_on(uint32_t delay_sec);
bool oracle_obs_output_start(obs_output_t *output);
#define obs_output_start oracle_obs_output_start
#define obs_output_start_service oracle_obs_output_start_service
#define obs_output_raw_audio_delay_on oracle_obs_output_raw_audio_delay_on
#include "libobs/obs-output-start-entry.c.h"
#undef obs_output_raw_audio_delay_on
#undef obs_output_start_service
#undef obs_output_start

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_data_check;
	bool no_starting_check;
	bool ignores_delay_active;
	bool no_warning;
	bool no_service_gate;
	bool skips_can_connect;
	bool skips_initialize;
	bool service_first;
	bool ignores_delay;
	bool signals_on_failure;
	bool no_signal;
	bool delay_start_signals;
	bool delay_start_succeeds;
};

static SS_TLS const struct mutant_shape *current_shape;

static bool mutant_service_refuses(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;
	if (m->no_service_gate || !oracle_obs_output_start_service(output->info.flags))
		return false;
	bool can = m->skips_can_connect || obs_service_can_try_to_connect(output->service);
	return !(can && (m->skips_initialize || obs_service_initialize(output->service, output)));
}

static bool mutant_start(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;

	if (!obs_output_valid(output, "obs_output_start"))
		return false;
	if (!m->no_data_check && !output->context.data)
		return false;

	obs_video_reset_lock();

	if (m->service_first && mutant_service_refuses(output)) {
		obs_video_reset_unlock();
		return false;
	}

	if (!m->no_starting_check && os_atomic_load_bool(&output->starting) &&
	    (m->ignores_delay_active || !delay_active(output))) {
		if (!m->no_warning)
			blog(LOG_WARNING, "Output '%s' is already starting", output->context.name);
		obs_video_reset_unlock();
		return false;
	}

	if (!m->service_first && mutant_service_refuses(output)) {
		obs_video_reset_unlock();
		return false;
	}

	if (!m->ignores_delay && oracle_obs_output_raw_audio_delay_on(output->delay_sec)) {
		bool started = obs_output_delay_start(output);
		if (m->delay_start_signals)
			do_output_signal(output, "starting");
		obs_video_reset_unlock();
		return m->delay_start_succeeds || started;
	}

	bool started = obs_output_actual_start(output);
	if ((started || m->signals_on_failure) && !m->no_signal)
		do_output_signal(output, "starting");
	obs_video_reset_unlock();
	return started;
}

#undef obs_video_reset_unlock
#undef obs_video_reset_lock

#undef do_output_signal
#undef obs_output_actual_start_checked
#undef obs_output_actual_start
#undef obs_output_delay_start
#undef obs_service_initialize
#undef obs_service_can_try_to_connect

#define SS_MUTANTS 13

static const struct mutant_shape shapes[SS_MUTANTS] = {
	{.no_data_check = true},        {.no_starting_check = true}, {.ignores_delay_active = true},
	{.no_warning = true},           {.no_service_gate = true},   {.skips_can_connect = true},
	{.skips_initialize = true},     {.service_first = true},     {.ignores_delay = true},
	{.signals_on_failure = true},   {.no_signal = true},         {.delay_start_signals = true},
	{.delay_start_succeeds = true},
};

typedef bool (*start_fn)(obs_output_t *output);

static void run(struct ss_log *log, start_fn fn, const struct ss_script *s)
{
	struct ss_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->log = log;
	state->script = s;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	output->context.data = s->data ? (void *)state : NULL;
	output->info.flags = s->flags;
	output->delay_sec = s->delay_sec;
	output->service = s->service ? (obs_service_t *)&state->service : NULL;
	os_atomic_set_bool(&output->starting, s->starting != 0);
	os_atomic_set_bool(&output->delay_active, s->delay_active != 0);

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(ss_log_handler, NULL);
	bool result = fn(s->null ? NULL : output);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_STATE, result,
	       (int64_t)os_atomic_load_bool(&output->starting) * 2 + os_atomic_load_bool(&output->delay_active));

	current_run = NULL;
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ss_log *x, const struct ss_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SS_LOG_MAX ? x->count : SS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ss_entry *a = &x->entries[i];
		const struct ss_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(start_fn expected, start_fn actual, const struct ss_script *s)
{
	struct ss_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SS_LOG_MAX || logs[1].count > SS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_start_entry_probe(start_fn actual, const struct ss_script *script);
unsigned oracle_output_start_entry_mutants(void);
unsigned oracle_output_start_entry_mutant_probe(unsigned index, const struct ss_script *script);
size_t oracle_output_start_entry_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_start_entry_script_size(void)
{
	return sizeof(struct ss_script);
}

/* The original against the Rust export. */
unsigned oracle_output_start_entry_probe(start_fn actual, const struct ss_script *script)
{
	return compare(oracle_obs_output_start, actual, script);
}

unsigned oracle_output_start_entry_mutants(void)
{
	return SS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_start_entry_mutant_probe(unsigned index, const struct ss_script *script)
{
	if (index >= SS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_start, mutant_start, script);
	current_shape = NULL;
	return result;
}
