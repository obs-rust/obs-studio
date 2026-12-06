/* Tier 3 (#6244): the unchanged obs_output_signal_stop() of
 * libobs/obs-output-signal-stop.c.h, renamed oracle_*, against the Rust
 * export.
 *
 * Both run on the same real-layout output: NULL or not, any retry setting,
 * with or without a reconnect callback (allowing or vetoing, and one that
 * flips reconnecting while it is asked, so the order of that load shows),
 * reconnecting or not, a delay active or capturing or not, and any code. The
 * export reaches it through the production adapter
 * (libobs/obs-output-signal-stop-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library).
 * reconnecting() and delay_active() are obs-output.c.h's, copied. The
 * original's policy is the C oracle_obs_output_reconnect_* of
 * oracle/output_reconnect.c, so the whole original is C.
 * obs_output_end_data_capture_internal(), output_reconnect() and
 * obs_output_end_data_capture() are recording stand-ins shared by both: each
 * records what it is called with and the stop code, reconnecting and delay
 * state it sees. Every log line goes through a recording log handler, with
 * its level and formatted text; after the call the log gets the stop code,
 * the flags and the restart references. Planted mutants of the original run
 * through the same probe. The one intentional difference is
 * output_reconnect's: a negative retry setting turns reconnecting off in
 * Rust and on in C, so the original runs it as 0 in
 * oracle_output_signal_stop_probe_off(). */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SG_TLS __declspec(thread)
#else
#define SG_TLS _Thread_local
#endif

#define SG_LOG_MAX 8

enum sg_op {
	OP_LOG = 1,
	OP_CALLBACK,
	OP_END_INTERNAL,
	OP_RECONNECT,
	OP_END,
	OP_STATE,
};

/* The call as the Rust test passes it. */
struct sg_script {
	uint8_t null;
	/* A reconnect callback is set, what it answers, and whether it flips
	 * reconnecting while it is asked. */
	uint8_t has_cb;
	uint8_t cb_allows;
	uint8_t cb_flips;
	uint8_t reconnecting;
	uint8_t delay_active;
	uint8_t delay_capturing;
	uint8_t spare;
	int32_t retry_max;
	int32_t code;
};

struct sg_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct sg_log {
	unsigned count;
	struct sg_entry entries[SG_LOG_MAX];
};

struct sg_run {
	struct sg_log *log;
	const struct sg_script *script;
	struct obs_output *output;
};

static SG_TLS struct sg_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct sg_log *log = current_run->log;
	if (log->count < SG_LOG_MAX) {
		struct sg_entry *e = &log->entries[log->count];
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
static void sg_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void sg_log_handler(int level, const char *format, va_list args, void *param)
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

/* The output's state as a stand-in sees it: the stop code, then
 * reconnecting, delay_active and delay_capturing as bits, then the restart
 * references. */
static int64_t state_of(struct obs_output *output)
{
	int64_t bits = (int64_t)os_atomic_load_bool(&output->reconnecting) |
		       (int64_t)os_atomic_load_bool(&output->delay_active) << 1 |
		       (int64_t)os_atomic_load_bool(&output->delay_capturing) << 2;
	uint64_t code = (uint32_t)output->stop_code;
	uint64_t refs = (uint16_t)os_atomic_load_long(&output->delay_restart_refs);
	return (int64_t)((code << 24) | ((uint64_t)bits << 16) | refs);
}

/* The unity-local helpers of obs-output.c.h, copied. */
static inline bool reconnecting(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->reconnecting);
}

static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

/* obs_output_end_data_capture_internal(), recorded for both sides. */
static void obs_output_end_data_capture_internal(obs_output_t *output, bool signal)
{
	record(OP_END_INTERNAL, (output == current_run->output) | (int64_t)signal << 1, state_of(output));
}

/* output_reconnect(), recorded for both sides. */
static void output_reconnect(struct obs_output *output, bool was_reconnecting)
{
	record(OP_RECONNECT, (output == current_run->output) | (int64_t)was_reconnecting << 1, state_of(output));
}

/* obs_output_end_data_capture(), recorded for both sides. */
static void sg_end_data_capture(obs_output_t *output)
{
	record(OP_END, output == current_run->output, state_of(output));
}

/* The reconnect callback, recorded for both sides. */
static bool sg_reconnect_cb(void *param, obs_output_t *output, int code)
{
	record(OP_CALLBACK, (param == current_run) | (int64_t)(output == current_run->output) << 1,
	       (int64_t)(((uint64_t)(uint32_t)code << 1) | reconnecting(output)));
	if (current_run->script->cb_flips)
		os_atomic_set_bool(&output->reconnecting, !reconnecting(output));
	return current_run->script->cb_allows != 0;
}

/* The production adapter the Rust export calls, under its real names. */
#define obs_output_end_data_capture sg_end_data_capture
#include "libobs/obs-output-signal-stop-fields.c.h"

/* The original, with the C policy of oracle/output_reconnect.c. */
bool oracle_obs_output_reconnect_active(int retry_max);
bool oracle_obs_output_reconnect_can(bool reconnecting, bool active, int code);
bool oracle_obs_output_reconnect_hold_first(bool delay_active);
void oracle_obs_output_signal_stop(obs_output_t *output, int code);
#define obs_output_signal_stop oracle_obs_output_signal_stop
#define obs_output_reconnect_active oracle_obs_output_reconnect_active
#define obs_output_reconnect_can oracle_obs_output_reconnect_can
#define obs_output_reconnect_hold_first oracle_obs_output_reconnect_hold_first
#include "libobs/obs-output-signal-stop.c.h"
#undef obs_output_reconnect_hold_first
#undef obs_output_reconnect_can
#undef obs_output_reconnect_active
#undef obs_output_signal_stop

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_stop_code;
	bool always_active;
	bool asks_when_inactive;
	bool ignores_veto;
	bool loads_before_callback;
	bool no_restart_ref;
	bool restart_ref_always;
	bool no_hold_first;
	bool holds_after_end;
	bool was_after_hold;
	bool signals_on_reconnect;
	bool no_clear_delay;
	bool clears_only_capturing;
	bool keeps_reconnecting;
	bool reconnects_success;
	bool any_code_reconnects;
};

static SG_TLS const struct mutant_shape *current_shape;

static bool mutant_can_reconnect(obs_output_t *output, int code)
{
	const struct mutant_shape *m = current_shape;
	bool active = m->always_active || oracle_obs_output_reconnect_active(output->reconnect_retry_max);
	bool was = m->loads_before_callback ? reconnecting(output) : false;

	if ((active || m->asks_when_inactive) && !check_reconnect_cb(output, code) && !m->ignores_veto)
		return false;

	if (!m->loads_before_callback)
		was = reconnecting(output);
	if (m->reconnects_success && was)
		return true;
	if (m->any_code_reconnects && active)
		return true;
	return oracle_obs_output_reconnect_can(was, active, code);
}

static void mutant_signal_stop(obs_output_t *output, int code)
{
	const struct mutant_shape *m = current_shape;

	if (!obs_output_valid(output, "obs_output_signal_stop"))
		return;

	if (!m->no_stop_code)
		output->stop_code = code;

	if (mutant_can_reconnect(output, code)) {
		bool was_reconnecting = reconnecting(output);

		if (m->restart_ref_always || (!m->no_restart_ref && delay_active(output)))
			os_atomic_inc_long(&output->delay_restart_refs);
		bool hold = !m->no_hold_first && oracle_obs_output_reconnect_hold_first(delay_active(output));
		if (hold && !m->holds_after_end)
			os_atomic_set_bool(&output->reconnecting, true);
		if (m->was_after_hold)
			was_reconnecting = reconnecting(output);
		obs_output_end_data_capture_internal(output, m->signals_on_reconnect);
		if (hold && m->holds_after_end)
			os_atomic_set_bool(&output->reconnecting, true);
		output_reconnect(output, was_reconnecting);
	} else {
		if (!m->no_clear_delay && delay_active(output)) {
			os_atomic_set_bool(&output->delay_capturing, false);
			if (!m->clears_only_capturing)
				os_atomic_set_bool(&output->delay_active, false);
		}
		if (!m->keeps_reconnecting && reconnecting(output))
			os_atomic_set_bool(&output->reconnecting, false);
		obs_output_end_data_capture(output);
	}
}

#undef obs_output_end_data_capture

#define SG_MUTANTS 16

static const struct mutant_shape shapes[SG_MUTANTS] = {
	{.no_stop_code = true},          {.always_active = true},         {.asks_when_inactive = true},
	{.ignores_veto = true},          {.loads_before_callback = true}, {.no_restart_ref = true},
	{.restart_ref_always = true},    {.no_hold_first = true},         {.holds_after_end = true},
	{.was_after_hold = true},        {.signals_on_reconnect = true},  {.no_clear_delay = true},
	{.clears_only_capturing = true}, {.keeps_reconnecting = true},    {.reconnects_success = true},
	{.any_code_reconnects = true},
};

typedef void (*signal_stop_fn)(obs_output_t *output, int code);

static void run(struct sg_log *log, signal_stop_fn fn, const struct sg_script *s)
{
	struct sg_run *state = calloc(1, sizeof(*state));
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
	output->stop_code = 7;
	output->reconnect_retry_max = s->retry_max;
	if (s->has_cb) {
		output->reconnect_callback.reconnect_cb = sg_reconnect_cb;
		output->reconnect_callback.param = state;
	}
	os_atomic_set_bool(&output->reconnecting, s->reconnecting != 0);
	os_atomic_set_bool(&output->delay_active, s->delay_active != 0);
	os_atomic_set_bool(&output->delay_capturing, s->delay_capturing != 0);

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(sg_log_handler, NULL);
	fn(s->null ? NULL : output, s->code);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_STATE, 0, state_of(output));

	current_run = NULL;
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sg_log *x, const struct sg_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SG_LOG_MAX ? x->count : SG_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sg_entry *a = &x->entries[i];
		const struct sg_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. The expected side runs
 * `e`, the actual side `s`. */
static unsigned compare2(signal_stop_fn expected, const struct sg_script *e, signal_stop_fn actual,
			 const struct sg_script *s)
{
	struct sg_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, e);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SG_LOG_MAX || logs[1].count > SG_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

static unsigned compare(signal_stop_fn expected, signal_stop_fn actual, const struct sg_script *s)
{
	return compare2(expected, s, actual, s);
}

unsigned oracle_output_signal_stop_probe(signal_stop_fn actual, const struct sg_script *script);
unsigned oracle_output_signal_stop_probe_off(signal_stop_fn actual, const struct sg_script *script);
unsigned oracle_output_signal_stop_mutants(void);
unsigned oracle_output_signal_stop_mutant_probe(unsigned index, const struct sg_script *script);
size_t oracle_output_signal_stop_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_signal_stop_script_size(void)
{
	return sizeof(struct sg_script);
}

/* The original against the Rust export. */
unsigned oracle_output_signal_stop_probe(signal_stop_fn actual, const struct sg_script *script)
{
	return compare(oracle_obs_output_signal_stop, actual, script);
}

/* The original with reconnecting off (a retry setting of 0) against the
 * Rust export with the script's own setting. */
unsigned oracle_output_signal_stop_probe_off(signal_stop_fn actual, const struct sg_script *script)
{
	struct sg_script off = *script;
	off.retry_max = 0;
	return compare2(oracle_obs_output_signal_stop, &off, actual, script);
}

unsigned oracle_output_signal_stop_mutants(void)
{
	return SG_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_signal_stop_mutant_probe(unsigned index, const struct sg_script *script)
{
	if (index >= SG_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_signal_stop, mutant_signal_stop, script);
	current_shape = NULL;
	return result;
}
