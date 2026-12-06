/* Tier 3 (#6221): the unchanged obs_output_force_stop() of
 * libobs/obs-output-force-stop.c.h, renamed oracle_*, against the Rust
 * export.
 *
 * Both run on the same real-layout output, with a real manual stopping event
 * (signaled when no stop is in progress), any stop code, and a NULL output.
 * The export reaches it through the production adapter
 * (libobs/obs-output-force-stop-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). stopping()
 * is obs-output.c.h's, copied. do_output_signal() and
 * obs_output_actual_stop() are recording stand-ins shared by both: the
 * signal records its name and the stop code it sees, the stop its force flag,
 * its timestamp and the stop code it sees. Every log line goes through a
 * recording log handler, with its level and formatted text; after the call
 * the log gets the stop code and whether a stop is in progress. Planted
 * mutants of the original run through the same probe. No intentional
 * differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define FS_TLS __declspec(thread)
#else
#define FS_TLS _Thread_local
#endif

#define FS_LOG_MAX 8

enum fs_op {
	OP_LOG = 1,
	OP_SIGNAL,
	OP_STOP,
	OP_STATE,
};

/* The call as the Rust test passes it. */
struct fs_script {
	uint8_t null;
	/* A stop is in progress: the stopping event is left unsignaled. */
	uint8_t in_progress;
	uint16_t spare;
	int32_t stop_code;
};

struct fs_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct fs_log {
	unsigned count;
	struct fs_entry entries[FS_LOG_MAX];
};

struct fs_run {
	struct fs_log *log;
	struct obs_output *output;
};

static FS_TLS struct fs_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct fs_log *log = current_run->log;
	if (log->count < FS_LOG_MAX) {
		struct fs_entry *e = &log->entries[log->count];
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
static void fs_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void fs_log_handler(int level, const char *format, va_list args, void *param)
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
static inline bool stopping(const struct obs_output *output)
{
	return os_event_try(output->stopping_event) == EAGAIN;
}

/* do_output_signal(), recorded for both sides, with the stop code the
 * signal's handlers would see. */
static void fs_signal(struct obs_output *output, const char *signal)
{
	record(OP_SIGNAL, output->stop_code, text_hash(signal));
}

/* obs_output_actual_stop(), recorded for both sides. */
static void fs_actual_stop(obs_output_t *output, bool force, uint64_t ts)
{
	record(OP_STOP, (int64_t)force * 1000 + output->stop_code, (int64_t)ts);
}

/* The production adapter the Rust export calls, under its real names. */
#define do_output_signal fs_signal
#define obs_output_actual_stop fs_actual_stop
#include "libobs/obs-output-force-stop-fields.c.h"

/* The original. */
void oracle_obs_output_force_stop(obs_output_t *output);
#define obs_output_force_stop oracle_obs_output_force_stop
#include "libobs/obs-output-force-stop.c.h"
#undef obs_output_force_stop

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool always_clear;
	bool never_clear;
	bool signal_first;
	bool no_signal;
	bool not_forced;
	bool timestamp;
	bool skip_stop_when_stopping;
	bool wrong_signal;
};

static FS_TLS const struct mutant_shape *current_shape;

static void mutant_force_stop(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;

	if (!obs_output_valid(output, "obs_output_force_stop"))
		return;

	bool was_stopping = stopping(output);
	if (m->always_clear || !was_stopping) {
		if (m->signal_first && !m->no_signal)
			do_output_signal(output, "stopping");
		if (!m->never_clear)
			output->stop_code = 0;
		if (!m->signal_first && !m->no_signal)
			do_output_signal(output, m->wrong_signal ? "stop" : "stopping");
	}
	if (m->skip_stop_when_stopping && was_stopping)
		return;
	obs_output_actual_stop(output, !m->not_forced, m->timestamp ? 1 : 0);
}

#undef obs_output_actual_stop
#undef do_output_signal

#define FS_MUTANTS 8

static const struct mutant_shape shapes[FS_MUTANTS] = {
	{.always_clear = true},
	{.never_clear = true},
	{.signal_first = true},
	{.no_signal = true},
	{.not_forced = true},
	{.timestamp = true},
	{.skip_stop_when_stopping = true},
	{.wrong_signal = true},
};

typedef void (*stop_fn)(obs_output_t *output);

static void run(struct fs_log *log, stop_fn fn, const struct fs_script *s)
{
	struct fs_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->log = log;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	output->stop_code = s->stop_code;
	if (os_event_init(&output->stopping_event, OS_EVENT_TYPE_MANUAL) != 0)
		abort();
	if (!s->in_progress)
		os_event_signal(output->stopping_event);

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(fs_log_handler, NULL);
	fn(s->null ? NULL : output);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_STATE, output->stop_code, stopping(output));

	current_run = NULL;
	os_event_destroy(output->stopping_event);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct fs_log *x, const struct fs_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < FS_LOG_MAX ? x->count : FS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct fs_entry *a = &x->entries[i];
		const struct fs_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(stop_fn expected, stop_fn actual, const struct fs_script *s)
{
	struct fs_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > FS_LOG_MAX || logs[1].count > FS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_force_stop_probe(stop_fn actual, const struct fs_script *script);
unsigned oracle_output_force_stop_mutants(void);
unsigned oracle_output_force_stop_mutant_probe(unsigned index, const struct fs_script *script);

/* The original against the Rust export. */
unsigned oracle_output_force_stop_probe(stop_fn actual, const struct fs_script *script)
{
	return compare(oracle_obs_output_force_stop, actual, script);
}

unsigned oracle_output_force_stop_mutants(void)
{
	return FS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_force_stop_mutant_probe(unsigned index, const struct fs_script *script)
{
	if (index >= FS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_force_stop, mutant_force_stop, script);
	current_shape = NULL;
	return result;
}
