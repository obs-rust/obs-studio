/* Tier 3 (#6248): the unchanged obs_output_end_data_capture() and
 * obs_output_end_data_capture_internal() of
 * libobs/obs-output-end-data-capture.c.h, renamed oracle_*, against the Rust
 * exports.
 *
 * Both run on the same real-layout output with a real stopping event: NULL or
 * not, starting, active, data active, a delay active or capturing, any
 * restart references, an end-capture thread running or joinable, any flags,
 * a thread start that works or fails, and any stop code; through the public
 * entry, and through the internal one with and without the signal. The
 * exports reach the output through the production adapter
 * (libobs/obs-output-end-data-capture-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library); the
 * internal one is the adapter's own obs_output_end_data_capture_internal(),
 * whose call into Rust goes to the export under test. active(),
 * delay_active(), data_active(), data_capture_ending() and
 * join_end_data_capture_thread() are obs-output.c.h's, copied.
 * stop_params_init(), signal_stop_params(), log_frame_info(), both thread
 * bodies, pthread_create() (answering the script's result) and
 * pthread_join() are recording stand-ins shared by both: each records what
 * it is given and the output's state as it sees it, and the stop parameters
 * carry a token from their copy to their signal. The original's decisions
 * are the C oracle_obs_output_stop_* of oracle/output_stop.c, so the whole
 * original is C. Every log line goes through a recording log handler, with
 * its level and formatted text; after the call the log gets the state.
 * Planted mutants of the original run through the same probe.
 *
 * The threads are the Rust owner's in libobs (#7705). Here the Rust side takes
 * the steps of the original instead, through the oracle_ed_* functions below;
 * the state after the call says whether the output has the created handle.
 *
 * Intentional difference (#7086): the Rust resets the stop code right after
 * the stop parameters copy it, before a thread starts or "stop" is sent; the
 * original resets it last, after the end thread can have woken a new start.
 * The fixed copy below is the original's body with only that reset moved
 * (the mutant body with reset_after_copy): it must match the Rust on every
 * call, and it differs from the original exactly where the reset is seen. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ED_TLS __declspec(thread)
#else
#define ED_TLS _Thread_local
#endif

#define ED_LOG_MAX 24

enum ed_op {
	OP_LOG = 1,
	OP_PARAMS,
	OP_SIGNAL,
	OP_FRAMES,
	OP_CREATE,
	OP_JOIN,
	OP_END_BODY,
	OP_SHUTDOWN_BODY,
	OP_STATE,
};

/* How the call is made. */
enum ed_mode {
	MODE_PUBLIC = 0,
	MODE_INTERNAL_QUIET = 1,
	MODE_INTERNAL_SIGNAL = 2,
};

/* The call as the Rust test passes it. */
struct ed_script {
	uint8_t null;
	uint8_t mode;
	uint8_t starting;
	uint8_t active;
	uint8_t data_active;
	uint8_t delay_active;
	uint8_t delay_capturing;
	uint8_t end_thread_active;
	uint8_t end_thread_joinable;
	uint8_t in_progress;
	uint8_t spare[2];
	uint32_t flags;
	int32_t restart_refs;
	int32_t create_ret;
	int32_t stop_code;
};

struct ed_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct ed_log {
	unsigned count;
	struct ed_entry entries[ED_LOG_MAX];
};

typedef void (*internal_fn)(obs_output_t *output, bool signal);

struct ed_run {
	struct ed_log *log;
	const struct ed_script *script;
	struct obs_output *output;
	internal_fn rust_internal;
	size_t tokens;
};

static ED_TLS struct ed_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct ed_log *log = current_run->log;
	if (log->count < ED_LOG_MAX) {
		struct ed_entry *e = &log->entries[log->count];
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
static void ed_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void ed_log_handler(int level, const char *format, va_list args, void *param)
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

/* The output's state as a stand-in sees it: the stop code, the flags as
 * bits, then the restart references. */
static int64_t state_of(struct obs_output *output)
{
	int64_t bits = (int64_t)os_atomic_load_bool(&output->starting) |
		       (int64_t)os_atomic_load_bool(&output->active) << 1 |
		       (int64_t)os_atomic_load_bool(&output->data_active) << 2 |
		       (int64_t)os_atomic_load_bool(&output->delay_active) << 3 |
		       (int64_t)os_atomic_load_bool(&output->delay_capturing) << 4 |
		       (int64_t)os_atomic_load_bool(&output->end_data_capture_thread_active) << 5 |
		       (int64_t)os_atomic_load_bool(&output->end_data_capture_thread_joinable) << 6 |
		       (int64_t)(os_event_try(output->stopping_event) == 0) << 7;
	uint64_t code = (uint32_t)output->stop_code;
	uint64_t refs = (uint16_t)os_atomic_load_long(&output->delay_restart_refs);
	return (int64_t)((code << 32) | ((uint64_t)bits << 16) | refs);
}

/* The unity-local helpers of obs-output.c.h, copied. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

static inline bool data_active(struct obs_output *output)
{
	return os_atomic_load_bool(&output->data_active);
}

static inline bool data_capture_ending(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->end_data_capture_thread_active);
}

/* pthread_join() and pthread_create(), recorded for both sides; a create
 * answers the script's result and runs nothing. */
static int ed_pthread_join(pthread_t thread, void **value)
{
	(void)thread;
	(void)value;
	record(OP_JOIN, 0, state_of(current_run->output));
	return 0;
}

static void *end_data_capture_thread(void *data);
static void *shutdown_unstarted_encoders_thread(void *data);

/* Every byte of the handle that a create answers. */
#define CREATED_HANDLE 0x5C

static int ed_pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*start)(void *), void *arg)
{
	struct obs_output *output = current_run->output;
	int64_t which = start == end_data_capture_thread ? 1 : start == shutdown_unstarted_encoders_thread ? 2 : 3;
	record(OP_CREATE, which | (int64_t)(arg == output) << 2 | (int64_t)(attr == NULL) << 4, state_of(output));
	/* The last record tells whether the handle is there. */
	if (current_run->script->create_ret == 0)
		memset(thread, CREATED_HANDLE, sizeof(*thread));
	return current_run->script->create_ret;
}

/* The mingw build renames every pthread function on the command line
 * (w32-pthreads): keep that name outside the original's copy. */
#pragma push_macro("pthread_join")
#pragma push_macro("pthread_create")
#undef pthread_join
#undef pthread_create
#define pthread_join ed_pthread_join
#define pthread_create ed_pthread_create

static inline void join_end_data_capture_thread(struct obs_output *output)
{
	if (os_atomic_exchange_bool(&output->end_data_capture_thread_joinable, false))
		pthread_join(output->end_data_capture_thread, NULL);
}

/* stop_params_init(): a token stands for the copy, carried to the signal. */
static inline void stop_params_init(struct obs_output *output, struct calldata *params)
{
	memset(params, 0, sizeof(*params));
	params->size = 0x5A00 + ++current_run->tokens;
	record(OP_PARAMS, (int64_t)params->size | (int64_t)(output == current_run->output) << 20, state_of(output));
}

static inline void signal_stop_params(struct obs_output *output, struct calldata *params)
{
	record(OP_SIGNAL, (int64_t)params->size | (int64_t)(output == current_run->output) << 20, state_of(output));
	memset(params, 0, sizeof(*params));
}

static void log_frame_info(struct obs_output *output)
{
	record(OP_FRAMES, output == current_run->output, state_of(output));
}

static void *end_data_capture_thread(void *data)
{
	record(OP_END_BODY, data == current_run->output, state_of(current_run->output));
	return NULL;
}

static void *shutdown_unstarted_encoders_thread(void *data)
{
	record(OP_SHUTDOWN_BODY, data == current_run->output, state_of(current_run->output));
	return NULL;
}

/* The steps of the original on the output's thread, for the Rust side. */
bool oracle_ed_ending(const obs_output_t *output);
void oracle_ed_join(obs_output_t *output);
int oracle_ed_start(obs_output_t *output, bool shutdown);
void oracle_ed_run_end(obs_output_t *output);

bool oracle_ed_ending(const obs_output_t *output)
{
	return data_capture_ending(output);
}

void oracle_ed_join(obs_output_t *output)
{
	join_end_data_capture_thread(output);
}

/* Without a thread, only a failed shutdown is not active any more. */
int oracle_ed_start(obs_output_t *output, bool shutdown)
{
	os_atomic_set_bool(&output->end_data_capture_thread_active, true);
	int ret = pthread_create(&output->end_data_capture_thread, NULL,
				 shutdown ? shutdown_unstarted_encoders_thread : end_data_capture_thread, output);
	if (ret == 0)
		os_atomic_set_bool(&output->end_data_capture_thread_joinable, true);
	else if (shutdown)
		os_atomic_set_bool(&output->end_data_capture_thread_active, false);
	return ret;
}

void oracle_ed_run_end(obs_output_t *output)
{
	end_data_capture_thread(output);
}

/* The adapter's call into Rust goes to the export under test. */
static void ed_with_signal(obs_output_t *output, bool signal)
{
	current_run->rust_internal(output, signal);
}

/* The production adapter the Rust exports call, under its real names. */
#define obs_output_end_data_capture_with_signal ed_with_signal
#include "libobs/obs-output-end-data-capture-fields.c.h"
#undef obs_output_end_data_capture_with_signal

/* The original, with the C decisions of oracle/output_stop.c. */
bool oracle_obs_output_stop_encoded(uint32_t flags);
bool oracle_obs_output_stop_has_video(uint32_t flags);
bool oracle_obs_output_stop_end_delay(long delay_restart_refs);
bool oracle_obs_output_stop_thread_failed(int ret);
void oracle_obs_output_end_data_capture(obs_output_t *output);
#define obs_output_end_data_capture oracle_obs_output_end_data_capture
#define obs_output_end_data_capture_internal oracle_obs_output_end_data_capture_internal
#define obs_output_stop_encoded oracle_obs_output_stop_encoded
#define obs_output_stop_has_video oracle_obs_output_stop_has_video
#define obs_output_stop_end_delay oracle_obs_output_stop_end_delay
#define obs_output_stop_thread_failed oracle_obs_output_stop_thread_failed
#include "libobs/obs-output-end-data-capture.c.h"
#undef obs_output_stop_thread_failed
#undef obs_output_stop_end_delay
#undef obs_output_stop_has_video
#undef obs_output_stop_encoded
#undef obs_output_end_data_capture_internal
#undef obs_output_end_data_capture

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_clear_starting;
	bool clears_starting_when_capturing;
	bool no_signal_inactive;
	bool no_reset_inactive;
	bool no_stopping_inactive;
	bool thread_for_raw;
	bool thread_while_ending;
	bool thread_when_active;
	bool no_join_before_shutdown;
	bool keeps_running_on_failure;
	bool joinable_on_failure;
	bool params_after_shutdown_thread;
	bool delay_always_ends;
	bool no_clear_delay_capturing;
	bool no_stopping_on_hold;
	bool frames_always;
	bool params_after_end_thread;
	bool no_warn;
	bool signals_unasked;
	bool no_reset_active;
	/* Not a mutant: the intentional difference of #7086. */
	bool reset_after_copy;
};

static ED_TLS const struct mutant_shape *current_shape;

static void mutant_internal(obs_output_t *output, bool signal)
{
	const struct mutant_shape *m = current_shape;
	int ret;

	if (!obs_output_valid(output, "obs_output_end_data_capture"))
		return;

	if (!m->no_clear_starting && !m->clears_starting_when_capturing)
		os_atomic_set_bool(&output->starting, false);

	if (!active(output) || !data_active(output)) {
		if (signal) {
			struct calldata params;
			if (!m->params_after_shutdown_thread)
				stop_params_init(output, &params);
			if (m->reset_after_copy)
				output->stop_code = OBS_OUTPUT_SUCCESS;
			if ((m->thread_when_active || !active(output)) &&
			    (m->thread_for_raw || oracle_obs_output_stop_encoded(output->info.flags)) &&
			    (m->thread_while_ending || !data_capture_ending(output))) {
				if (!m->no_join_before_shutdown)
					join_end_data_capture_thread(output);
				os_atomic_set_bool(&output->end_data_capture_thread_active, true);
				ret = pthread_create(&output->end_data_capture_thread, NULL,
						     shutdown_unstarted_encoders_thread, output);
				if (oracle_obs_output_stop_thread_failed(ret)) {
					if (!m->keeps_running_on_failure)
						os_atomic_set_bool(&output->end_data_capture_thread_active, false);
					if (m->joinable_on_failure)
						os_atomic_set_bool(&output->end_data_capture_thread_joinable, true);
				} else {
					os_atomic_set_bool(&output->end_data_capture_thread_joinable, true);
				}
			}
			if (m->params_after_shutdown_thread)
				stop_params_init(output, &params);
			if (!m->no_signal_inactive)
				signal_stop_params(output, &params);
			else
				calldata_free(&params);
			if (!m->no_reset_inactive && !m->reset_after_copy)
				output->stop_code = OBS_OUTPUT_SUCCESS;
			if (!m->no_stopping_inactive)
				os_event_signal(output->stopping_event);
		}
		return;
	}

	if (m->clears_starting_when_capturing)
		os_atomic_set_bool(&output->starting, false);

	if (delay_active(output)) {
		if (!m->no_clear_delay_capturing)
			os_atomic_set_bool(&output->delay_capturing, false);

		if (m->delay_always_ends ||
		    oracle_obs_output_stop_end_delay(os_atomic_load_long(&output->delay_restart_refs))) {
			os_atomic_set_bool(&output->delay_active, false);
		} else {
			if (!m->no_stopping_on_hold)
				os_event_signal(output->stopping_event);
			return;
		}
	}

	os_atomic_set_bool(&output->data_active, false);

	if (m->frames_always || oracle_obs_output_stop_has_video(output->info.flags))
		log_frame_info(output);

	join_end_data_capture_thread(output);

	struct calldata params = {0};
	bool signals = signal || m->signals_unasked;
	if (signal && !m->params_after_end_thread) {
		stop_params_init(output, &params);
		if (m->reset_after_copy)
			output->stop_code = OBS_OUTPUT_SUCCESS;
	}

	os_atomic_set_bool(&output->end_data_capture_thread_active, true);
	ret = pthread_create(&output->end_data_capture_thread, NULL, end_data_capture_thread, output);
	if (oracle_obs_output_stop_thread_failed(ret)) {
		if (!m->no_warn)
			blog(LOG_WARNING,
			     "Failed to create end_data_capture_thread "
			     "for output '%s'!",
			     output->context.name);
		end_data_capture_thread(output);
	} else {
		os_atomic_set_bool(&output->end_data_capture_thread_joinable, true);
	}

	if (signal && m->params_after_end_thread)
		stop_params_init(output, &params);

	if (signals) {
		signal_stop_params(output, &params);
		if (!m->no_reset_active && !m->reset_after_copy)
			output->stop_code = OBS_OUTPUT_SUCCESS;
	}
}

#undef pthread_create
#undef pthread_join
#pragma pop_macro("pthread_create")
#pragma pop_macro("pthread_join")

#define ED_MUTANTS 20

static const struct mutant_shape shapes[ED_MUTANTS] = {
	{.no_clear_starting = true},       {.clears_starting_when_capturing = true},
	{.no_signal_inactive = true},      {.no_reset_inactive = true},
	{.no_stopping_inactive = true},    {.thread_for_raw = true},
	{.thread_while_ending = true},     {.thread_when_active = true},
	{.no_join_before_shutdown = true}, {.keeps_running_on_failure = true},
	{.joinable_on_failure = true},     {.params_after_shutdown_thread = true},
	{.delay_always_ends = true},       {.no_clear_delay_capturing = true},
	{.no_stopping_on_hold = true},     {.frames_always = true},
	{.params_after_end_thread = true}, {.no_warn = true},
	{.signals_unasked = true},         {.no_reset_active = true},
};

/* The original with only the reset moved: the Rust's intended behavior. */
static const struct mutant_shape fixed_shape = {.reset_after_copy = true};

/* One side of a comparison: the public entry, or the internal one with the
 * script's signal. */
struct ed_side {
	void (*public_entry)(obs_output_t *output);
	internal_fn internal;
	internal_fn rust_internal;
};

static void run(struct ed_log *log, const struct ed_side *side, const struct ed_script *s)
{
	struct ed_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->log = log;
	state->script = s;
	state->rust_internal = side->rust_internal;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	output->info.flags = s->flags;
	output->stop_code = s->stop_code;
	if (os_event_init(&output->stopping_event, OS_EVENT_TYPE_MANUAL) != 0)
		abort();
	if (!s->in_progress)
		os_event_signal(output->stopping_event);
	os_atomic_set_bool(&output->starting, s->starting != 0);
	os_atomic_set_bool(&output->active, s->active != 0);
	os_atomic_set_bool(&output->data_active, s->data_active != 0);
	os_atomic_set_bool(&output->delay_active, s->delay_active != 0);
	os_atomic_set_bool(&output->delay_capturing, s->delay_capturing != 0);
	os_atomic_set_bool(&output->end_data_capture_thread_active, s->end_thread_active != 0);
	os_atomic_set_bool(&output->end_data_capture_thread_joinable, s->end_thread_joinable != 0);
	os_atomic_set_long(&output->delay_restart_refs, s->restart_refs);

	obs_output_t *arg = s->null ? NULL : output;
	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(ed_log_handler, NULL);
	if (s->mode == MODE_PUBLIC)
		side->public_entry(arg);
	else
		side->internal(arg, s->mode == MODE_INTERNAL_SIGNAL);
	base_set_log_handler(saved_handler, saved_param);

	unsigned char handle[sizeof(pthread_t)];
	memset(handle, CREATED_HANDLE, sizeof(handle));
	bool stored = memcmp(&output->end_data_capture_thread, handle, sizeof(handle)) == 0;
	record(OP_STATE, (int64_t)state->tokens | (int64_t)stored << 8, state_of(output));

	current_run = NULL;
	os_event_destroy(output->stopping_event);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ed_log *x, const struct ed_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < ED_LOG_MAX ? x->count : ED_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ed_entry *a = &x->entries[i];
		const struct ed_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(const struct ed_side *expected, const struct ed_side *actual, const struct ed_script *s)
{
	struct ed_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > ED_LOG_MAX || logs[1].count > ED_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

static void mutant_public(obs_output_t *output)
{
	mutant_internal(output, true);
}

static const struct ed_side original = {
	.public_entry = oracle_obs_output_end_data_capture,
	.internal = oracle_obs_output_end_data_capture_internal,
};

unsigned oracle_output_end_data_capture_probe(void (*public_entry)(obs_output_t *output), internal_fn rust_internal,
					      const struct ed_script *script);
unsigned oracle_output_end_data_capture_fixed_probe(void (*public_entry)(obs_output_t *output),
						    internal_fn rust_internal, const struct ed_script *script);
unsigned oracle_output_end_data_capture_fixed_differs(const struct ed_script *script);
unsigned oracle_output_end_data_capture_mutants(void);
unsigned oracle_output_end_data_capture_mutant_probe(unsigned index, const struct ed_script *script);
size_t oracle_output_end_data_capture_script_size(void);
size_t oracle_output_end_data_capture_calldata_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_end_data_capture_script_size(void)
{
	return sizeof(struct ed_script);
}

/* struct calldata's size, which the Rust Calldata mirrors. */
size_t oracle_output_end_data_capture_calldata_size(void)
{
	return sizeof(struct calldata);
}

/* The original against the Rust exports: the public one, and the internal
 * one through the adapter's obs_output_end_data_capture_internal(). */
unsigned oracle_output_end_data_capture_probe(void (*public_entry)(obs_output_t *output), internal_fn rust_internal,
					      const struct ed_script *script)
{
	const struct ed_side actual = {
		.public_entry = public_entry,
		.internal = obs_output_end_data_capture_internal,
		.rust_internal = rust_internal,
	};
	return compare(&original, &actual, script);
}

static const struct ed_side fixed = {
	.public_entry = mutant_public,
	.internal = mutant_internal,
};

/* The fixed copy against the Rust exports, on any input. */
unsigned oracle_output_end_data_capture_fixed_probe(void (*public_entry)(obs_output_t *output),
						    internal_fn rust_internal, const struct ed_script *script)
{
	const struct ed_side actual = {
		.public_entry = public_entry,
		.internal = obs_output_end_data_capture_internal,
		.rust_internal = rust_internal,
	};
	current_shape = &fixed_shape;
	unsigned result = compare(&fixed, &actual, script);
	current_shape = NULL;
	return result;
}

/* The original against the fixed copy: where the intentional difference is
 * seen. */
unsigned oracle_output_end_data_capture_fixed_differs(const struct ed_script *script)
{
	current_shape = &fixed_shape;
	unsigned result = compare(&original, &fixed, script);
	current_shape = NULL;
	return result;
}

unsigned oracle_output_end_data_capture_mutants(void)
{
	return ED_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_end_data_capture_mutant_probe(unsigned index, const struct ed_script *script)
{
	if (index >= ED_MUTANTS)
		return 0;
	const struct ed_side mutant = {
		.public_entry = mutant_public,
		.internal = mutant_internal,
	};
	current_shape = &shapes[index];
	unsigned result = compare(&original, &mutant, script);
	current_shape = NULL;
	return result;
}
