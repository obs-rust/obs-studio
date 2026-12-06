/* Tier 3 (#6231): the unchanged obs_output_can_begin_data_capture() of
 * libobs/obs-output-can-begin-data-capture.c.h, renamed oracle_*, against
 * the Rust export.
 *
 * Both run on the same real-layout output: NULL or not, any delay_active,
 * active and end-capture joinable state, any info.flags, any occupancy of
 * the video and audio encoder slots, a video, an audio and a service or
 * not, and any flags argument. The export reaches it through the
 * production adapter (libobs/obs-output-can-begin-data-capture-fields.c.h,
 * compiled here under its own names, the one definition of each step in
 * the oracle library). The original's gate is the C
 * oracle_obs_output_begin_gate() of oracle/output_video_checks.c, so the
 * whole original is C. active() and delay_active() are obs-output.c.h's,
 * copied. join_end_data_capture_thread() and can_begin_data_capture() are
 * recording stand-ins shared by both: the join records whether a thread was
 * joinable and clears it, as the real one does (no thread is started); the
 * check records itself and runs obs-output.c.h's presence check, copied,
 * over the C oracle_obs_output_capture_ready(). Every log line goes through
 * a recording log handler, with its level and formatted text; then the
 * result and whether a thread is still joinable are logged. The two loads
 * are not recorded: the C passes them as arguments, in an unspecified
 * order, and they have no effect. Planted mutants of the original run
 * through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define CB_TLS __declspec(thread)
#else
#define CB_TLS _Thread_local
#endif

#define CB_LOG_MAX 8

enum cb_op {
	OP_LOG = 1,
	OP_JOIN,
	OP_READY,
	OP_RESULT,
	OP_STATE,
};

/* The call as the Rust test passes it. */
struct cb_script {
	uint8_t null;
	uint8_t delay_active;
	uint8_t active;
	/* end_data_capture_thread_joinable */
	uint8_t joinable;
	uint8_t video;
	uint8_t audio;
	uint8_t service;
	uint8_t spare;
	/* bit i: video_encoders[i] is set (i < MAX_OUTPUT_VIDEO_ENCODERS) */
	uint16_t video_encoders;
	/* bit i: audio_encoders[i] is set (i < MAX_OUTPUT_AUDIO_ENCODERS) */
	uint16_t audio_encoders;
	/* info.flags */
	uint32_t flags;
	/* the caller's flags argument */
	uint32_t call_flags;
};

struct cb_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct cb_log {
	unsigned count;
	struct cb_entry entries[CB_LOG_MAX];
};

struct cb_run {
	struct cb_log *log;
	struct obs_output *output;
};

static CB_TLS struct cb_run *current_run;

/* Stand-ins for the pointers the check looks at: never dereferenced. */
static char stand_in[MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS + 3];

static void record(unsigned op, int64_t a, int64_t b)
{
	struct cb_log *log = current_run->log;
	if (log->count < CB_LOG_MAX) {
		struct cb_entry *e = &log->entries[log->count];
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
static void cb_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void cb_log_handler(int level, const char *format, va_list args, void *param)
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

/* The unity-local helpers of obs-output.c.h, copied. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

/* join_end_data_capture_thread(), recorded for both sides: no thread is
 * started, so only the flag is exchanged. */
static inline void join_end_data_capture_thread(struct obs_output *output)
{
	bool joinable = os_atomic_exchange_bool(&output->end_data_capture_thread_joinable, false);
	record(OP_JOIN, joinable, 0);
}

bool oracle_obs_output_capture_ready(const struct obs_output_capture_presence *presence);
enum obs_output_begin_action oracle_obs_output_begin_gate(bool, bool);

/* can_begin_data_capture() of obs-output.c.h, copied over the C presence
 * check, recorded for both sides. */
static bool can_begin_data_capture(const struct obs_output *output)
{
	struct obs_output_capture_presence presence = {
		.flags = output->info.flags,
		.video = output->video != NULL,
		.audio = output->audio != NULL,
		.service = output->service != NULL,
	};

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (output->video_encoders[i])
			presence.video_encoders |= (uint32_t)1 << i;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (output->audio_encoders[i])
			presence.audio_encoders |= (uint32_t)1 << i;
	}

	bool ready = oracle_obs_output_capture_ready(&presence);
	record(OP_READY, ready, 0);
	return ready;
}

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-output-can-begin-data-capture-fields.c.h"

/* The original, with the C gate. */
bool oracle_obs_output_can_begin_data_capture(const obs_output_t *output, uint32_t flags);
#define obs_output_can_begin_data_capture oracle_obs_output_can_begin_data_capture
#define obs_output_begin_gate oracle_obs_output_begin_gate
#include "libobs/obs-output-can-begin-data-capture.c.h"
#undef obs_output_begin_gate
#undef obs_output_can_begin_data_capture

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool flags_refuse;
	bool wrong_name;
	bool null_true;
	bool join_first;
	bool active_first;
	bool delay_false;
	bool skip_active;
	bool no_join;
	bool join_after;
	bool negate;
};

static CB_TLS const struct mutant_shape *current_shape;

static bool mutant_can_begin(const obs_output_t *output, uint32_t flags)
{
	const struct mutant_shape *m = current_shape;

	if (m->flags_refuse && flags != 0)
		return false;
	if (!obs_output_valid(output, m->wrong_name ? "obs_output_can_begin" : "obs_output_can_begin_data_capture"))
		return m->null_true;

	struct obs_output *o = (struct obs_output *)(uintptr_t)output;
	if (m->join_first)
		join_end_data_capture_thread(o);
	bool d = delay_active(output);
	bool a = active(output);
	if (m->active_first) {
		if (a)
			return false;
		if (d)
			return true;
	} else {
		if (d)
			return !m->delay_false;
		if (a && !m->skip_active)
			return false;
	}
	if (!m->join_first && !m->no_join && !m->join_after)
		join_end_data_capture_thread(o);
	bool ready = can_begin_data_capture(output);
	if (m->join_after)
		join_end_data_capture_thread(o);
	return m->negate ? !ready : ready;
}

#define CB_MUTANTS 10

static const struct mutant_shape shapes[CB_MUTANTS] = {
	{.flags_refuse = true}, {.wrong_name = true},  {.null_true = true},   {.join_first = true},
	{.active_first = true}, {.delay_false = true}, {.skip_active = true}, {.no_join = true},
	{.join_after = true},   {.negate = true},
};

typedef bool (*can_begin_fn)(const obs_output_t *output, uint32_t flags);

static void run(struct cb_log *log, can_begin_fn fn, const struct cb_script *s)
{
	struct cb_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->log = log;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	output->info.flags = s->flags;
	os_atomic_set_bool(&output->delay_active, s->delay_active != 0);
	os_atomic_set_bool(&output->active, s->active != 0);
	os_atomic_set_bool(&output->end_data_capture_thread_joinable, s->joinable != 0);
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (s->video_encoders & (1u << i))
			output->video_encoders[i] = (obs_encoder_t *)&stand_in[i];
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (s->audio_encoders & (1u << i))
			output->audio_encoders[i] = (obs_encoder_t *)&stand_in[MAX_OUTPUT_VIDEO_ENCODERS + i];
	}
	if (s->video)
		output->video = (video_t *)&stand_in[MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS];
	if (s->audio)
		output->audio = (audio_t *)&stand_in[MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS + 1];
	if (s->service)
		output->service = (obs_service_t *)&stand_in[MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS + 2];

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(cb_log_handler, NULL);
	bool result = fn(s->null ? NULL : output, s->call_flags);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_RESULT, result, 0);
	record(OP_STATE, os_atomic_load_bool(&output->end_data_capture_thread_joinable),
	       (int64_t)os_atomic_load_bool(&output->delay_active) * 2 + os_atomic_load_bool(&output->active));

	current_run = NULL;
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct cb_log *x, const struct cb_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < CB_LOG_MAX ? x->count : CB_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct cb_entry *a = &x->entries[i];
		const struct cb_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(can_begin_fn expected, can_begin_fn actual, const struct cb_script *s)
{
	struct cb_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > CB_LOG_MAX || logs[1].count > CB_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_can_begin_data_capture_probe(can_begin_fn actual, const struct cb_script *script);
unsigned oracle_output_can_begin_data_capture_mutants(void);
unsigned oracle_output_can_begin_data_capture_mutant_probe(unsigned index, const struct cb_script *script);
size_t oracle_output_can_begin_data_capture_script_size(void);

/* The original against the Rust export. */
unsigned oracle_output_can_begin_data_capture_probe(can_begin_fn actual, const struct cb_script *script)
{
	return compare(oracle_obs_output_can_begin_data_capture, actual, script);
}

unsigned oracle_output_can_begin_data_capture_mutants(void)
{
	return CB_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_can_begin_data_capture_mutant_probe(unsigned index, const struct cb_script *script)
{
	if (index >= CB_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_can_begin_data_capture, mutant_can_begin, script);
	current_shape = NULL;
	return result;
}

/* The script's size as the C lays it out, checked by the Rust test. */
size_t oracle_output_can_begin_data_capture_script_size(void)
{
	return sizeof(struct cb_script);
}
