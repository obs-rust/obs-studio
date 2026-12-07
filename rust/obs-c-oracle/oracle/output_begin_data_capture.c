/* Tier 3 (#6261): the unchanged obs_output_begin_data_capture() and
 * obs_output_begin_data_capture_internal() of
 * libobs/obs-output-begin-data-capture.c.h, renamed oracle_*, against the
 * Rust export.
 *
 * Both run on the same real-layout output: NULL or not, starting, active,
 * data active, a delay active, reconnecting, a delivered packet and a frame
 * count, any flags, a delayed capture and a capture check that answer yes or
 * no, and an "activate" handler that turns the delay on or not. The export
 * reaches the output through the production adapter
 * (libobs/obs-output-begin-data-capture-fields.c.h, compiled here under its
 * own names, the one definition of each step in the oracle library).
 * active(), reconnecting() and delay_active() are obs-output.c.h's, copied.
 * begin_delayed_capture(), reset_raw_output(), can_begin_data_capture(),
 * pair_encoders(), hook_data_capture(), calculate_batch_size(),
 * obs_service_activate() and every signal (do_output_signal(), and
 * signal_start() and signal_reconnect_success() through it) are recording
 * stand-ins shared by both: each records what it is given and the output's
 * state as it sees it. The original's decisions are the C
 * oracle_obs_output_start_* of oracle/output_start.c, so the whole original
 * is C. Every log line goes through a recording log handler, with its level
 * and formatted text; after the call the log gets the result and the state.
 * Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define BD_TLS __declspec(thread)
#else
#define BD_TLS _Thread_local
#endif

#define BD_LOG_MAX 24

enum bd_op {
	OP_LOG = 1,
	OP_DELAYED,
	OP_RESET_RAW,
	OP_CAN_BEGIN,
	OP_PAIR,
	OP_HOOK,
	OP_BATCH,
	OP_SERVICE,
	OP_SIGNAL,
	OP_RESULT,
};

/* The call as the Rust test passes it. */
struct bd_script {
	uint8_t null;
	uint8_t starting;
	uint8_t active;
	uint8_t data_active;
	uint8_t delay_active;
	uint8_t reconnecting;
	uint8_t delivered_packet;
	uint8_t delay_capturing;
	/* What begin_delayed_capture() and can_begin_data_capture() answer. */
	uint8_t delayed;
	uint8_t can_begin;
	/* "activate" turns the delay on. */
	uint8_t delay_on_activate;
	uint8_t spare;
	uint32_t flags;
	int32_t total_frames;
};

struct bd_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct bd_log {
	unsigned count;
	struct bd_entry entries[BD_LOG_MAX];
};

struct bd_run {
	struct bd_log *log;
	const struct bd_script *script;
	struct obs_output *output;
};

static BD_TLS struct bd_run *current_run;

/* The service the output holds: only its address is passed on. */
static int bd_service;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct bd_log *log = current_run->log;
	if (log->count < BD_LOG_MAX) {
		struct bd_entry *e = &log->entries[log->count];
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
static void bd_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void bd_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	/* Drop an oracle_ prefix, should a renamed function name itself. */
	char *found;
	while ((found = strstr(text, "oracle_")) != NULL)
		memmove(found, found + 7, strlen(found + 7) + 1);
	if (current_run)
		record(OP_LOG, level, text_hash(text));
}

/* The output's state as a stand-in sees it: the flags as bits, then the
 * frame count. */
static int64_t state_of(const struct obs_output *output)
{
	int64_t bits = (int64_t)os_atomic_load_bool(&output->starting) |
		       (int64_t)os_atomic_load_bool(&output->active) << 1 |
		       (int64_t)os_atomic_load_bool(&output->data_active) << 2 |
		       (int64_t)os_atomic_load_bool(&output->delay_active) << 3 |
		       (int64_t)os_atomic_load_bool(&output->reconnecting) << 4 |
		       (int64_t)os_atomic_load_bool(&output->delivered_packet) << 5 |
		       (int64_t)os_atomic_load_bool(&output->delay_capturing) << 6;
	uint64_t frames = (uint32_t)os_atomic_load_long(&output->total_frames);
	return (int64_t)(((uint64_t)bits << 32) | frames);
}

static int64_t is_own(const void *output)
{
	return output == current_run->output;
}

/* The unity-local helpers of obs-output.c.h: the three loads copied, the
 * rest recording stand-ins. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->reconnecting);
}

static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

static bool begin_delayed_capture(obs_output_t *output)
{
	record(OP_DELAYED, is_own(output), state_of(output));
	return current_run->script->delayed != 0;
}

static void reset_raw_output(obs_output_t *output)
{
	record(OP_RESET_RAW, is_own(output), state_of(output));
}

static bool can_begin_data_capture(const struct obs_output *output)
{
	record(OP_CAN_BEGIN, is_own(output), state_of(output));
	return current_run->script->can_begin != 0;
}

static inline void pair_encoders(obs_output_t *output)
{
	record(OP_PAIR, is_own(output), state_of(output));
}

static void hook_data_capture(struct obs_output *output)
{
	record(OP_HOOK, is_own(output), state_of(output));
}

static void calculate_batch_size(struct obs_output *output)
{
	record(OP_BATCH, is_own(output), state_of(output));
}

static void bd_service_activate(obs_service_t *service)
{
	record(OP_SERVICE, service == (obs_service_t *)&bd_service, state_of(current_run->output));
}

/* do_output_signal(): "activate" may turn the delay on. */
static void bd_output_signal(struct obs_output *output, const char *signal)
{
	record(OP_SIGNAL, text_hash(signal) * 2 + is_own(output), state_of(output));
	if (strcmp(signal, "activate") == 0 && current_run->script->delay_on_activate)
		os_atomic_set_bool(&output->delay_active, true);
}

#define do_output_signal bd_output_signal
#define obs_service_activate bd_service_activate

static inline void signal_start(struct obs_output *output)
{
	do_output_signal(output, "start");
}

static inline void signal_reconnect_success(struct obs_output *output)
{
	do_output_signal(output, "reconnect_success");
}

/* The production adapter, renamed bd_real_*: the real names below run it
 * for this oracle's output. */
#define obs_output_begin_data_capture_entry_valid bd_real_valid
#define obs_output_begin_data_capture_entry_delay_active bd_real_delay_active
#define obs_output_begin_data_capture_entry_begin_delayed bd_real_begin_delayed
#define obs_output_begin_data_capture_entry_active bd_real_active
#define obs_output_begin_data_capture_entry_clear_total_frames bd_real_clear_total_frames
#define obs_output_begin_data_capture_entry_clear_delivered_packet bd_real_clear_delivered_packet
#define obs_output_begin_data_capture_entry_flags bd_real_flags
#define obs_output_begin_data_capture_entry_reset_raw bd_real_reset_raw
#define obs_output_begin_data_capture_entry_can_begin bd_real_can_begin
#define obs_output_begin_data_capture_entry_pair bd_real_pair
#define obs_output_begin_data_capture_entry_set_data_active bd_real_set_data_active
#define obs_output_begin_data_capture_entry_hook bd_real_hook
#define obs_output_begin_data_capture_entry_batch_size bd_real_batch_size
#define obs_output_begin_data_capture_entry_activate_service bd_real_activate_service
#define obs_output_begin_data_capture_entry_signal_activate bd_real_signal_activate
#define obs_output_begin_data_capture_entry_set_active bd_real_set_active
#define obs_output_begin_data_capture_entry_reconnecting bd_real_reconnecting
#define obs_output_begin_data_capture_entry_signal_reconnect_success bd_real_signal_reconnect_success
#define obs_output_begin_data_capture_entry_clear_reconnecting bd_real_clear_reconnecting
#define obs_output_begin_data_capture_entry_signal_starting bd_real_signal_starting
#define obs_output_begin_data_capture_entry_signal_start bd_real_signal_start
#define obs_output_begin_data_capture_entry_clear_starting bd_real_clear_starting
#include "libobs/obs-output-begin-data-capture-fields.c.h"
#undef obs_output_begin_data_capture_entry_clear_starting
#undef obs_output_begin_data_capture_entry_signal_start
#undef obs_output_begin_data_capture_entry_signal_starting
#undef obs_output_begin_data_capture_entry_clear_reconnecting
#undef obs_output_begin_data_capture_entry_signal_reconnect_success
#undef obs_output_begin_data_capture_entry_reconnecting
#undef obs_output_begin_data_capture_entry_set_active
#undef obs_output_begin_data_capture_entry_signal_activate
#undef obs_output_begin_data_capture_entry_activate_service
#undef obs_output_begin_data_capture_entry_batch_size
#undef obs_output_begin_data_capture_entry_hook
#undef obs_output_begin_data_capture_entry_set_data_active
#undef obs_output_begin_data_capture_entry_pair
#undef obs_output_begin_data_capture_entry_can_begin
#undef obs_output_begin_data_capture_entry_reset_raw
#undef obs_output_begin_data_capture_entry_flags
#undef obs_output_begin_data_capture_entry_clear_delivered_packet
#undef obs_output_begin_data_capture_entry_clear_total_frames
#undef obs_output_begin_data_capture_entry_active
#undef obs_output_begin_data_capture_entry_begin_delayed
#undef obs_output_begin_data_capture_entry_delay_active
#undef obs_output_begin_data_capture_entry_valid

/* The adapter under its real names, the one definition in the test binary.
 * The delay parity (tests/output/delay_parity.rs) also calls
 * obs_output_begin_data_capture(), from the original delay and from the Rust
 * delay shim, on test outputs of its own layout: an output that is not this
 * oracle's run is one of those, and its whole begin is the delay parity's
 * recording stand-in, which it registers here, reached as the delayed
 * capture (a delay active, nothing else read or written). */
typedef bool (*foreign_begin_fn)(void *output);
static foreign_begin_fn foreign_begin;

void oracle_output_begin_data_capture_set_foreign(foreign_begin_fn begin);
void oracle_output_begin_data_capture_set_foreign(foreign_begin_fn begin)
{
	foreign_begin = begin;
}

bool obs_output_begin_data_capture_entry_valid(const obs_output_t *output, const char *func);
bool obs_output_begin_data_capture_entry_delay_active(const obs_output_t *output);
bool obs_output_begin_data_capture_entry_begin_delayed(obs_output_t *output);
bool obs_output_begin_data_capture_entry_active(const obs_output_t *output);
void obs_output_begin_data_capture_entry_clear_total_frames(obs_output_t *output);
void obs_output_begin_data_capture_entry_clear_delivered_packet(obs_output_t *output);
uint32_t obs_output_begin_data_capture_entry_flags(const obs_output_t *output);
void obs_output_begin_data_capture_entry_reset_raw(obs_output_t *output);
bool obs_output_begin_data_capture_entry_can_begin(const obs_output_t *output);
void obs_output_begin_data_capture_entry_pair(obs_output_t *output);
void obs_output_begin_data_capture_entry_set_data_active(obs_output_t *output);
void obs_output_begin_data_capture_entry_hook(obs_output_t *output);
void obs_output_begin_data_capture_entry_batch_size(obs_output_t *output);
void obs_output_begin_data_capture_entry_activate_service(obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_activate(obs_output_t *output);
void obs_output_begin_data_capture_entry_set_active(obs_output_t *output);
bool obs_output_begin_data_capture_entry_reconnecting(const obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_reconnect_success(obs_output_t *output);
void obs_output_begin_data_capture_entry_clear_reconnecting(obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_starting(obs_output_t *output);
void obs_output_begin_data_capture_entry_signal_start(obs_output_t *output);
void obs_output_begin_data_capture_entry_clear_starting(obs_output_t *output);

static bool own(const obs_output_t *output)
{
	return current_run && output == current_run->output;
}

/* A foreign output reaches only the delayed capture; any other step on one
 * is a mistake. */
static void not_foreign(const obs_output_t *output)
{
	if (!own(output))
		abort();
}

bool obs_output_begin_data_capture_entry_valid(const obs_output_t *output, const char *func)
{
	return bd_real_valid(output, func);
}

bool obs_output_begin_data_capture_entry_delay_active(const obs_output_t *output)
{
	return !own(output) || bd_real_delay_active(output);
}

bool obs_output_begin_data_capture_entry_begin_delayed(obs_output_t *output)
{
	if (!own(output)) {
		if (!foreign_begin)
			abort();
		return foreign_begin(output);
	}
	return bd_real_begin_delayed(output);
}

bool obs_output_begin_data_capture_entry_active(const obs_output_t *output)
{
	not_foreign(output);
	return bd_real_active(output);
}

void obs_output_begin_data_capture_entry_clear_total_frames(obs_output_t *output)
{
	not_foreign(output);
	bd_real_clear_total_frames(output);
}

void obs_output_begin_data_capture_entry_clear_delivered_packet(obs_output_t *output)
{
	not_foreign(output);
	bd_real_clear_delivered_packet(output);
}

uint32_t obs_output_begin_data_capture_entry_flags(const obs_output_t *output)
{
	not_foreign(output);
	return bd_real_flags(output);
}

void obs_output_begin_data_capture_entry_reset_raw(obs_output_t *output)
{
	not_foreign(output);
	bd_real_reset_raw(output);
}

bool obs_output_begin_data_capture_entry_can_begin(const obs_output_t *output)
{
	not_foreign(output);
	return bd_real_can_begin(output);
}

void obs_output_begin_data_capture_entry_pair(obs_output_t *output)
{
	not_foreign(output);
	bd_real_pair(output);
}

void obs_output_begin_data_capture_entry_set_data_active(obs_output_t *output)
{
	not_foreign(output);
	bd_real_set_data_active(output);
}

void obs_output_begin_data_capture_entry_hook(obs_output_t *output)
{
	not_foreign(output);
	bd_real_hook(output);
}

void obs_output_begin_data_capture_entry_batch_size(obs_output_t *output)
{
	not_foreign(output);
	bd_real_batch_size(output);
}

void obs_output_begin_data_capture_entry_activate_service(obs_output_t *output)
{
	not_foreign(output);
	bd_real_activate_service(output);
}

void obs_output_begin_data_capture_entry_signal_activate(obs_output_t *output)
{
	not_foreign(output);
	bd_real_signal_activate(output);
}

void obs_output_begin_data_capture_entry_set_active(obs_output_t *output)
{
	not_foreign(output);
	bd_real_set_active(output);
}

bool obs_output_begin_data_capture_entry_reconnecting(const obs_output_t *output)
{
	not_foreign(output);
	return bd_real_reconnecting(output);
}

void obs_output_begin_data_capture_entry_signal_reconnect_success(obs_output_t *output)
{
	not_foreign(output);
	bd_real_signal_reconnect_success(output);
}

void obs_output_begin_data_capture_entry_clear_reconnecting(obs_output_t *output)
{
	not_foreign(output);
	bd_real_clear_reconnecting(output);
}

void obs_output_begin_data_capture_entry_signal_starting(obs_output_t *output)
{
	not_foreign(output);
	bd_real_signal_starting(output);
}

void obs_output_begin_data_capture_entry_signal_start(obs_output_t *output)
{
	not_foreign(output);
	bd_real_signal_start(output);
}

/* A foreign output's starting flag is its own fixture's business. */
void obs_output_begin_data_capture_entry_clear_starting(obs_output_t *output)
{
	if (own(output))
		bd_real_clear_starting(output);
}

/* The original, with the C decisions of oracle/output_start.c. */
bool oracle_obs_output_start_reset_raw(uint32_t flags);
bool oracle_obs_output_start_pair(uint32_t flags);
bool oracle_obs_output_start_service(uint32_t flags);
bool oracle_obs_output_begin_data_capture(obs_output_t *output, uint32_t flags);
#define obs_output_begin_data_capture oracle_obs_output_begin_data_capture
#define obs_output_begin_data_capture_internal oracle_obs_output_begin_data_capture_internal
#define obs_output_start_reset_raw oracle_obs_output_start_reset_raw
#define obs_output_start_pair oracle_obs_output_start_pair
#define obs_output_start_service oracle_obs_output_start_service
#include "libobs/obs-output-begin-data-capture.c.h"
#undef obs_output_start_service
#undef obs_output_start_pair
#undef obs_output_start_reset_raw
#undef obs_output_begin_data_capture_internal
#undef obs_output_begin_data_capture

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_delay_route;
	bool delayed_always_true;
	bool active_not_refused;
	bool no_clear_total_frames;
	bool no_clear_delivered;
	bool reset_raw_inverted;
	bool ignores_can_begin;
	bool pair_always;
	bool data_active_after_hook;
	bool no_batch;
	bool service_always;
	bool active_before_activate;
	bool clear_reconnecting_first;
	bool no_starting_route;
	bool no_clear_starting_on_failure;
	bool clear_starting_first;
	bool no_hook;
	bool returns_false;
};

static BD_TLS const struct mutant_shape *current_shape;

static bool mutant_internal(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;

	if (!m->no_delay_route && delay_active(output))
		return begin_delayed_capture(output) || m->delayed_always_true;
	if (!m->active_not_refused && active(output))
		return false;

	if (!m->no_clear_total_frames)
		os_atomic_set_long(&output->total_frames, 0);
	if (!m->no_clear_delivered)
		os_atomic_set_bool(&output->delivered_packet, false);

	if (oracle_obs_output_start_reset_raw(output->info.flags) != m->reset_raw_inverted)
		reset_raw_output(output);

	if (!can_begin_data_capture(output) && !m->ignores_can_begin)
		return false;

	if (m->pair_always || oracle_obs_output_start_pair(output->info.flags))
		pair_encoders(output);

	if (!m->data_active_after_hook)
		os_atomic_set_bool(&output->data_active, true);
	if (!m->no_hook)
		hook_data_capture(output);
	if (m->data_active_after_hook)
		os_atomic_set_bool(&output->data_active, true);

	if (!m->no_batch)
		calculate_batch_size(output);

	if (m->service_always || oracle_obs_output_start_service(output->info.flags))
		obs_service_activate(output->service);

	if (m->active_before_activate)
		os_atomic_set_bool(&output->active, true);
	do_output_signal(output, "activate");
	os_atomic_set_bool(&output->active, true);

	if (reconnecting(output)) {
		if (m->clear_reconnecting_first)
			os_atomic_set_bool(&output->reconnecting, false);
		signal_reconnect_success(output);
		os_atomic_set_bool(&output->reconnecting, false);
	} else if (!m->no_starting_route && delay_active(output)) {
		do_output_signal(output, "starting");
	} else {
		signal_start(output);
	}

	return !m->returns_false;
}

static bool mutant_begin(obs_output_t *output, uint32_t flags)
{
	const struct mutant_shape *m = current_shape;
	(void)flags;

	if (!obs_output_valid(output, "obs_output_begin_data_capture"))
		return false;

	if (m->clear_starting_first)
		os_atomic_set_bool(&output->starting, false);
	bool success = mutant_internal(output);
	if (!m->no_clear_starting_on_failure || success)
		os_atomic_set_bool(&output->starting, false);
	return success;
}

#undef obs_service_activate
#undef do_output_signal

#define BD_MUTANTS 18

static const struct mutant_shape shapes[BD_MUTANTS] = {
	{.no_delay_route = true},
	{.delayed_always_true = true},
	{.active_not_refused = true},
	{.no_clear_total_frames = true},
	{.no_clear_delivered = true},
	{.reset_raw_inverted = true},
	{.ignores_can_begin = true},
	{.pair_always = true},
	{.data_active_after_hook = true},
	{.no_batch = true},
	{.service_always = true},
	{.active_before_activate = true},
	{.clear_reconnecting_first = true},
	{.no_starting_route = true},
	{.no_clear_starting_on_failure = true},
	{.clear_starting_first = true},
	{.no_hook = true},
	{.returns_false = true},
};

typedef bool (*begin_fn)(obs_output_t *output, uint32_t flags);

static void run(struct bd_log *log, begin_fn begin, const struct bd_script *s)
{
	struct bd_run *state = calloc(1, sizeof(*state));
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
	output->info.flags = s->flags;
	output->service = (obs_service_t *)&bd_service;
	os_atomic_set_bool(&output->starting, s->starting != 0);
	os_atomic_set_bool(&output->active, s->active != 0);
	os_atomic_set_bool(&output->data_active, s->data_active != 0);
	os_atomic_set_bool(&output->delay_active, s->delay_active != 0);
	os_atomic_set_bool(&output->reconnecting, s->reconnecting != 0);
	os_atomic_set_bool(&output->delivered_packet, s->delivered_packet != 0);
	os_atomic_set_bool(&output->delay_capturing, s->delay_capturing != 0);
	os_atomic_set_long(&output->total_frames, s->total_frames);

	obs_output_t *arg = s->null ? NULL : output;
	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(bd_log_handler, NULL);
	bool result = begin(arg, 0x5A5A5A5Au);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_RESULT, result, state_of(output));

	current_run = NULL;
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct bd_log *x, const struct bd_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < BD_LOG_MAX ? x->count : BD_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct bd_entry *a = &x->entries[i];
		const struct bd_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(begin_fn expected, begin_fn actual, const struct bd_script *s)
{
	struct bd_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > BD_LOG_MAX || logs[1].count > BD_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_begin_data_capture_probe(begin_fn rust_begin, const struct bd_script *script);
unsigned oracle_output_begin_data_capture_mutants(void);
unsigned oracle_output_begin_data_capture_mutant_probe(unsigned index, const struct bd_script *script);
size_t oracle_output_begin_data_capture_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_begin_data_capture_script_size(void)
{
	return sizeof(struct bd_script);
}

/* The original against the Rust export. */
unsigned oracle_output_begin_data_capture_probe(begin_fn rust_begin, const struct bd_script *script)
{
	return compare(oracle_obs_output_begin_data_capture, rust_begin, script);
}

unsigned oracle_output_begin_data_capture_mutants(void)
{
	return BD_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_begin_data_capture_mutant_probe(unsigned index, const struct bd_script *script)
{
	if (index >= BD_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_begin_data_capture, mutant_begin, script);
	current_shape = NULL;
	return result;
}
