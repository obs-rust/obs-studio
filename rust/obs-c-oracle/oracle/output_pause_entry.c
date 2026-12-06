/* Tier 3 (#6236): the unchanged obs_output_pause() of
 * libobs/obs-output-pause-entry.c.h, renamed oracle_*, against the Rust
 * export.
 *
 * Both run on the same real-layout output: NULL or not, any info.flags, any
 * active and paused state, a route that succeeds or refuses, and either
 * pause argument. The export reaches it through the production adapter
 * (libobs/obs-output-pause-entry-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). The
 * original's gates are the C oracle_obs_output_pause_allowed() and
 * _already() of oracle/output_pause.c, so the whole original is C.
 * flag_encoded() is obs-output.c.h's, copied. obs_encoded_output_pause(),
 * obs_raw_output_pause() and do_output_signal() are recording stand-ins
 * shared by both: each route records its argument and the paused state it
 * sees and answers as the script says; the signal records its name and the
 * paused state its handlers would see. Every log line goes through a
 * recording log handler, with its level and formatted text; then the result
 * and the paused state are logged. Planted mutants of the original run
 * through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define PE_TLS __declspec(thread)
#else
#define PE_TLS _Thread_local
#endif

#define PE_LOG_MAX 8

enum pe_op {
	OP_LOG = 1,
	OP_ENCODED,
	OP_RAW,
	OP_SIGNAL,
	OP_RESULT,
	OP_STATE,
};

/* The call as the Rust test passes it. */
struct pe_script {
	uint8_t null;
	uint8_t active;
	uint8_t paused;
	/* The route (encoders or raw record) succeeds. */
	uint8_t route_ok;
	/* The caller's pause argument. */
	uint8_t pause;
	uint8_t spare[3];
	/* info.flags */
	uint32_t flags;
};

struct pe_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct pe_log {
	unsigned count;
	struct pe_entry entries[PE_LOG_MAX];
};

struct pe_run {
	struct pe_log *log;
	struct obs_output *output;
	bool route_ok;
};

static PE_TLS struct pe_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct pe_log *log = current_run->log;
	if (log->count < PE_LOG_MAX) {
		struct pe_entry *e = &log->entries[log->count];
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
static void pe_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void pe_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	/* Drop an oracle_ prefix, should a name carry one. */
	char *found;
	while ((found = strstr(text, "oracle_")) != NULL)
		memmove(found, found + 7, strlen(found + 7) + 1);
	if (current_run)
		record(OP_LOG, level, text_hash(text));
}

/* The unity-local helper of obs-output.c.h, copied. */
static inline bool flag_encoded(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
}

/* obs_encoded_output_pause(), recorded for both sides. */
static bool obs_encoded_output_pause(obs_output_t *output, bool pause)
{
	record(OP_ENCODED, pause, os_atomic_load_bool(&output->paused));
	return current_run->route_ok;
}

/* obs_raw_output_pause(), recorded for both sides. */
static bool obs_raw_output_pause(obs_output_t *output, bool pause)
{
	record(OP_RAW, pause, os_atomic_load_bool(&output->paused));
	return current_run->route_ok;
}

/* do_output_signal(), recorded for both sides, with the paused state the
 * signal's handlers would see. */
static void pe_signal(struct obs_output *output, const char *signal)
{
	record(OP_SIGNAL, os_atomic_load_bool(&output->paused), text_hash(signal));
}

/* The production adapter the Rust export calls, under its real names. */
#define do_output_signal pe_signal
#include "libobs/obs-output-pause-entry-fields.c.h"

/* The original, with the C gates. */
bool oracle_obs_output_pause_allowed(uint32_t flags);
bool oracle_obs_output_pause_already(bool paused, bool pause);
bool oracle_obs_output_pause(obs_output_t *output, bool pause);
#define obs_output_pause oracle_obs_output_pause
#define obs_output_pause_allowed oracle_obs_output_pause_allowed
#define obs_output_pause_already oracle_obs_output_pause_already
#include "libobs/obs-output-pause-entry.c.h"
#undef obs_output_pause_already
#undef obs_output_pause_allowed
#undef obs_output_pause

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool wrong_name;
	bool null_true;
	bool no_flag_check;
	bool no_active_check;
	bool already_false;
	bool invert_route;
	bool store_on_failure;
	bool no_signal;
	bool swap_signal;
	bool signal_before_store;
	bool no_log;
	bool wrong_prefix;
};

static PE_TLS const struct mutant_shape *current_shape;

static bool mutant_pause(obs_output_t *output, bool pause)
{
	const struct mutant_shape *m = current_shape;
	bool success;

	if (!obs_output_valid(output, m->wrong_name ? "obs_output_pause2" : "obs_output_pause"))
		return m->null_true;
	if (!m->no_flag_check && !oracle_obs_output_pause_allowed(output->info.flags))
		return false;
	if (!m->no_active_check && !os_atomic_load_bool(&output->active))
		return false;
	if (oracle_obs_output_pause_already(os_atomic_load_bool(&output->paused), pause))
		return !m->already_false;

	success = flag_encoded(output) != m->invert_route ? obs_encoded_output_pause(output, pause)
							  : obs_raw_output_pause(output, pause);
	if (success || m->store_on_failure) {
		const char *signal = pause != m->swap_signal ? "pause" : "unpause";
		if (m->signal_before_store && !m->no_signal)
			do_output_signal(output, signal);
		os_atomic_set_bool(&output->paused, pause);
		if (!m->signal_before_store && !m->no_signal)
			do_output_signal(output, signal);
		if (!m->no_log)
			blog(LOG_INFO, "output %s %spaused", output->context.name,
			     pause != m->wrong_prefix ? "" : "un");
	}
	return success;
}

#undef do_output_signal

#define PE_MUTANTS 12

static const struct mutant_shape shapes[PE_MUTANTS] = {
	{.wrong_name = true},    {.null_true = true},           {.no_flag_check = true},    {.no_active_check = true},
	{.already_false = true}, {.invert_route = true},        {.store_on_failure = true}, {.no_signal = true},
	{.swap_signal = true},   {.signal_before_store = true}, {.no_log = true},           {.wrong_prefix = true},
};

typedef bool (*pause_fn)(obs_output_t *output, bool pause);

static void run(struct pe_log *log, pause_fn fn, const struct pe_script *s)
{
	struct pe_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->log = log;
	state->route_ok = s->route_ok != 0;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	output->info.flags = s->flags;
	os_atomic_set_bool(&output->active, s->active != 0);
	os_atomic_set_bool(&output->paused, s->paused != 0);

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(pe_log_handler, NULL);
	bool result = fn(s->null ? NULL : output, s->pause != 0);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_RESULT, result, 0);
	record(OP_STATE, os_atomic_load_bool(&output->paused), os_atomic_load_bool(&output->active));

	current_run = NULL;
	free(state->output);
	free(state);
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
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(pause_fn expected, pause_fn actual, const struct pe_script *s)
{
	struct pe_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > PE_LOG_MAX || logs[1].count > PE_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_pause_entry_probe(pause_fn actual, const struct pe_script *script);
unsigned oracle_output_pause_entry_mutants(void);
unsigned oracle_output_pause_entry_mutant_probe(unsigned index, const struct pe_script *script);
size_t oracle_output_pause_entry_script_size(void);

/* The original against the Rust export. */
unsigned oracle_output_pause_entry_probe(pause_fn actual, const struct pe_script *script)
{
	return compare(oracle_obs_output_pause, actual, script);
}

unsigned oracle_output_pause_entry_mutants(void)
{
	return PE_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_pause_entry_mutant_probe(unsigned index, const struct pe_script *script)
{
	if (index >= PE_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_pause, mutant_pause, script);
	current_shape = NULL;
	return result;
}

/* The script's size as the C lays it out, checked by the Rust test. */
size_t oracle_output_pause_entry_script_size(void)
{
	return sizeof(struct pe_script);
}
