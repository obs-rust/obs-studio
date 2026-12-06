/* Tier 3 (#6239): the unchanged obs_output_stop() of
 * libobs/obs-output-stop-entry.c.h, renamed oracle_*, against the Rust
 * export.
 *
 * Both run on the same real-layout output: with or without plugin data,
 * active or reconnecting or both or neither, any flags and delay, a real
 * manual stopping event (signaled when no stop is in progress), any stop
 * code, and a NULL output. The export reaches it through the production
 * adapter (libobs/obs-output-stop-entry-fields.c.h, compiled here under its
 * own names, the one definition of each step in the oracle library).
 * active(), reconnecting() and stopping() are obs-output.c.h's, copied. The
 * original's gates are the C oracle_obs_output_stop_encoded() and
 * _delay_on() of oracle/output_stop.c, so the whole original is C.
 * obs_output_force_stop(), obs_output_delay_stop(), do_output_signal(),
 * os_gettime_ns() and obs_output_actual_stop() are recording stand-ins shared
 * by both: each records what it is called with and the stop code it sees;
 * the clock answers a different time on each read. Every log line goes
 * through a recording log handler, with its level and formatted text; after
 * the call the log gets the stop code and whether a stop is in progress.
 * Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SE_TLS __declspec(thread)
#else
#define SE_TLS _Thread_local
#endif

#define SE_LOG_MAX 8

enum se_op {
	OP_LOG = 1,
	OP_FORCE_STOP,
	OP_DELAY_STOP,
	OP_SIGNAL,
	OP_CLOCK,
	OP_STOP,
	OP_STATE,
};

/* The call as the Rust test passes it. */
struct se_script {
	uint8_t null;
	uint8_t data;
	uint8_t active;
	uint8_t reconnecting;
	/* A stop is in progress: the stopping event is left unsignaled. */
	uint8_t in_progress;
	uint8_t spare[3];
	uint32_t flags;
	int32_t stop_code;
	uint64_t active_delay_ns;
};

struct se_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct se_log {
	unsigned count;
	struct se_entry entries[SE_LOG_MAX];
};

struct se_run {
	struct se_log *log;
	struct obs_output *output;
	uint64_t clock;
};

static SE_TLS struct se_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct se_log *log = current_run->log;
	if (log->count < SE_LOG_MAX) {
		struct se_entry *e = &log->entries[log->count];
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
static void se_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void se_log_handler(int level, const char *format, va_list args, void *param)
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

/* The unity-local helpers of obs-output.c.h, copied. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->reconnecting);
}

static inline bool stopping(const struct obs_output *output)
{
	return os_event_try(output->stopping_event) == EAGAIN;
}

/* obs_output_force_stop(), recorded for both sides. */
static void se_force_stop(obs_output_t *output)
{
	record(OP_FORCE_STOP, output->stop_code, 0);
}

/* obs_output_delay_stop(), recorded for both sides. */
static void se_delay_stop(obs_output_t *output)
{
	record(OP_DELAY_STOP, output->stop_code, 0);
}

/* do_output_signal(), recorded for both sides, with the stop code the
 * signal's handlers would see. */
static void se_signal(struct obs_output *output, const char *signal)
{
	record(OP_SIGNAL, output->stop_code, text_hash(signal));
}

/* os_gettime_ns(), recorded for both sides: a new time on each read. */
static uint64_t se_clock(void)
{
	uint64_t now = current_run->clock;
	current_run->clock += 1000;
	record(OP_CLOCK, (int64_t)now, 0);
	return now;
}

/* obs_output_actual_stop(), recorded for both sides. */
static void se_actual_stop(obs_output_t *output, bool force, uint64_t ts)
{
	record(OP_STOP, (int64_t)force * 1000 + output->stop_code, (int64_t)ts);
}

/* The production adapter the Rust export calls, under its real names. */
#define obs_output_force_stop se_force_stop
#define obs_output_delay_stop se_delay_stop
#define do_output_signal se_signal
#define os_gettime_ns se_clock
#define obs_output_actual_stop se_actual_stop
#include "libobs/obs-output-stop-entry-fields.c.h"

/* The original, with the C gates of oracle/output_stop.c. */
bool oracle_obs_output_stop_encoded(uint32_t flags);
bool oracle_obs_output_stop_delay_on(uint64_t active_delay_ns);
void oracle_obs_output_stop(obs_output_t *output);
#define obs_output_stop oracle_obs_output_stop
#define obs_output_stop_encoded oracle_obs_output_stop_encoded
#define obs_output_stop_delay_on oracle_obs_output_stop_delay_on
#include "libobs/obs-output-stop-entry.c.h"
#undef obs_output_stop_delay_on
#undef obs_output_stop_encoded
#undef obs_output_stop

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_data_check;
	bool no_idle_check;
	bool idle_ignores_reconnecting;
	bool no_force_stop;
	bool delay_ignores_flags;
	bool delay_ignores_delay;
	bool repeat_when_stopping;
	bool no_signal;
	bool forced;
	bool timestamp_zero;
	bool delay_only_when_not_stopping;
	bool wrong_signal;
};

static SE_TLS const struct mutant_shape *current_shape;

static void mutant_stop(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;

	if (!obs_output_valid(output, "obs_output_stop"))
		return;
	if (!m->no_data_check && !output->context.data)
		return;
	if (!m->no_idle_check && !active(output) && (m->idle_ignores_reconnecting || !reconnecting(output)))
		return;
	if (!m->no_force_stop && reconnecting(output)) {
		obs_output_force_stop(output);
		return;
	}

	bool encoded = m->delay_ignores_flags || oracle_obs_output_stop_encoded(output->info.flags);
	bool delay = m->delay_ignores_delay || oracle_obs_output_stop_delay_on(output->active_delay_ns);
	if (encoded && delay && !(m->delay_only_when_not_stopping && stopping(output))) {
		obs_output_delay_stop(output);
	} else if (m->repeat_when_stopping || !stopping(output)) {
		if (!m->no_signal)
			do_output_signal(output, m->wrong_signal ? "stop" : "stopping");
		obs_output_actual_stop(output, m->forced, m->timestamp_zero ? 0 : os_gettime_ns());
	}
}

#undef obs_output_actual_stop
#undef os_gettime_ns
#undef do_output_signal
#undef obs_output_delay_stop
#undef obs_output_force_stop

#define SE_MUTANTS 12

static const struct mutant_shape shapes[SE_MUTANTS] = {
	{.no_data_check = true},
	{.no_idle_check = true},
	{.idle_ignores_reconnecting = true},
	{.no_force_stop = true},
	{.delay_ignores_flags = true},
	{.delay_ignores_delay = true},
	{.repeat_when_stopping = true},
	{.no_signal = true},
	{.forced = true},
	{.timestamp_zero = true},
	{.delay_only_when_not_stopping = true},
	{.wrong_signal = true},
};

typedef void (*stop_fn)(obs_output_t *output);

static void run(struct se_log *log, stop_fn fn, const struct se_script *s)
{
	struct se_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->log = log;
	state->clock = UINT64_C(5000000000);
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	output->context.data = s->data ? (void *)state : NULL;
	output->info.flags = s->flags;
	output->active_delay_ns = s->active_delay_ns;
	output->stop_code = s->stop_code;
	os_atomic_set_bool(&output->active, s->active != 0);
	os_atomic_set_bool(&output->reconnecting, s->reconnecting != 0);
	if (os_event_init(&output->stopping_event, OS_EVENT_TYPE_MANUAL) != 0)
		abort();
	if (!s->in_progress)
		os_event_signal(output->stopping_event);

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(se_log_handler, NULL);
	fn(s->null ? NULL : output);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_STATE, output->stop_code, stopping(output));

	current_run = NULL;
	os_event_destroy(output->stopping_event);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct se_log *x, const struct se_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SE_LOG_MAX ? x->count : SE_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct se_entry *a = &x->entries[i];
		const struct se_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(stop_fn expected, stop_fn actual, const struct se_script *s)
{
	struct se_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SE_LOG_MAX || logs[1].count > SE_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_stop_entry_probe(stop_fn actual, const struct se_script *script);
unsigned oracle_output_stop_entry_mutants(void);
unsigned oracle_output_stop_entry_mutant_probe(unsigned index, const struct se_script *script);
size_t oracle_output_stop_entry_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_stop_entry_script_size(void)
{
	return sizeof(struct se_script);
}

/* The original against the Rust export. */
unsigned oracle_output_stop_entry_probe(stop_fn actual, const struct se_script *script)
{
	return compare(oracle_obs_output_stop, actual, script);
}

unsigned oracle_output_stop_entry_mutants(void)
{
	return SE_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_stop_entry_mutant_probe(unsigned index, const struct se_script *script)
{
	if (index >= SE_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_stop, mutant_stop, script);
	current_shape = NULL;
	return result;
}
