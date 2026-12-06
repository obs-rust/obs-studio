/* Tier 3 (#6212): the unchanged obs_output_initialize_encoders() of
 * libobs/obs-output-initialize-encoders.c.h, renamed oracle_*, against the
 * Rust export.
 *
 * Both run on the same real-layout output and encoders: any occupancy of
 * the video and audio slots, each slot with its own encoder, any of them
 * failing to initialize, with or without a last error. The export reaches
 * them through the production adapter
 * (libobs/obs-output-initialize-encoders-fields.c.h, compiled here under
 * its own names, the one definition of each step in the oracle library).
 * active(), delay_active() and log_flag_encoded() are obs-output.c.h's,
 * copied, so both sides log the same. obs_encoder_initialize(),
 * obs_encoder_get_last_error() and obs_output_set_last_error() are
 * recording stand-ins, renamed in the adapter and the original alike. Every
 * log line goes through a recording log handler, with its level and
 * formatted text, and the result ends the log. Planted mutants of the
 * original run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define IE_TLS __declspec(thread)
#else
#define IE_TLS _Thread_local
#endif

#define IE_LOG_MAX 40

enum ie_op {
	OP_LOG = 1,
	OP_INIT,
	OP_GET_ERROR,
	OP_SET_ERROR,
	OP_RESULT,
};

/* The call as the Rust test passes it. Bit i of a mask is video slot i or
 * audio slot i. */
struct ie_script {
	uint8_t null;
	uint8_t active;
	uint8_t delay_active;
	uint8_t audio_slots;
	uint8_t audio_failing;
	uint8_t audio_errors;
	uint16_t video_slots;
	uint16_t video_failing;
	uint16_t video_errors;
	uint32_t flags;
	uint32_t call_flags;
};

struct ie_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct ie_log {
	unsigned count;
	struct ie_entry entries[IE_LOG_MAX];
};

struct ie_run {
	struct ie_log *log;
	const struct ie_script *script;
	struct obs_output *output;
	/* Video slot i holds encoders[i], audio slot i encoders[MAX_V + i]. */
	struct obs_encoder *encoders[MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS];
};

static IE_TLS struct ie_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct ie_log *log = current_run->log;
	if (log->count < IE_LOG_MAX) {
		struct ie_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

/* 0 NULL, i + 1 encoder i, 99 anything else. */
static int64_t encoder_index(const struct obs_encoder *encoder)
{
	if (!encoder)
		return 0;
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (encoder == current_run->encoders[i])
			return i + 1;
	}
	return 99;
}

static int64_t text_hash(const char *text)
{
	if (!text)
		return 0;
	uint64_t hash = UINT64_C(1469598103934665603);
	for (; *text; text++) {
		hash ^= (unsigned char)*text;
		hash *= UINT64_C(1099511628211);
	}
	return (int64_t)(hash >> 1);
}

#if defined(__GNUC__) || defined(__clang__)
static void ie_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void ie_log_handler(int level, const char *format, va_list args, void *param)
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

/* Whether encoder i (0-based, video then audio) fails, and has an error. */
static bool script_bit(unsigned i, uint16_t video, uint8_t audio)
{
	if (i < MAX_OUTPUT_VIDEO_ENCODERS)
		return (video & (1u << i)) != 0;
	return (audio & (1u << (i - MAX_OUTPUT_VIDEO_ENCODERS))) != 0;
}

/* The recording stand-ins. */
static bool ie_encoder_initialize(obs_encoder_t *encoder)
{
	int64_t index = encoder_index(encoder);
	record(OP_INIT, index, 0);
	if (index < 1 || index > MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS)
		return false;
	const struct ie_script *s = current_run->script;
	return !script_bit((unsigned)index - 1, s->video_failing, s->audio_failing);
}

static const char *ie_encoder_get_last_error(obs_encoder_t *encoder)
{
	int64_t index = encoder_index(encoder);
	record(OP_GET_ERROR, index, 0);
	if (index < 1 || index > MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS)
		return NULL;
	const struct ie_script *s = current_run->script;
	if (!script_bit((unsigned)index - 1, s->video_errors, s->audio_errors))
		return NULL;
	return index <= MAX_OUTPUT_VIDEO_ENCODERS ? "video failure" : "audio failure";
}

static void ie_output_set_last_error(obs_output_t *output, const char *message)
{
	record(OP_SET_ERROR, output == current_run->output ? 1 : 99, text_hash(message));
}

#define obs_encoder_initialize ie_encoder_initialize
#define obs_encoder_get_last_error ie_encoder_get_last_error
#define obs_output_set_last_error ie_output_set_last_error

/* The unity-local helpers of obs-output.c.h, copied. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool delay_active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->delay_active);
}

static inline bool flag_encoded(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
}

static inline bool log_flag_encoded(const struct obs_output *output, const char *func_name, bool inverse_log)
{
	const char *prefix = inverse_log ? "n encoded" : " raw";
	bool ret = flag_encoded(output);
	if ((!inverse_log && !ret) || (inverse_log && ret))
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a%s output", output->context.name, func_name,
		     prefix);
	return ret;
}

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-output-initialize-encoders-fields.c.h"

/* The original. */
bool oracle_obs_output_initialize_encoders(obs_output_t *output, uint32_t flags);
#define obs_output_initialize_encoders oracle_obs_output_initialize_encoders
#include "libobs/obs-output-initialize-encoders.c.h"
#undef obs_output_initialize_encoders

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool active_first;
	bool active_false;
	bool audio_first;
	bool keep_going;
	bool no_error;
	bool short_audio;
	bool ignore_output_flags;
	bool error_before_init;
};

static IE_TLS const struct mutant_shape *current_shape;

static bool mutant_slots(obs_output_t *output, obs_encoder_t **slots, size_t count)
{
	const struct mutant_shape *m = current_shape;
	bool ok = true;
	for (size_t i = 0; i < count; i++) {
		obs_encoder_t *encoder = slots[i];
		if (!encoder)
			continue;
		if (m->error_before_init)
			obs_output_set_last_error(output, obs_encoder_get_last_error(encoder));
		if (!obs_encoder_initialize(encoder)) {
			if (!m->no_error && !m->error_before_init)
				obs_output_set_last_error(output, obs_encoder_get_last_error(encoder));
			if (!m->keep_going)
				return false;
			ok = false;
		}
	}
	return ok;
}

static bool mutant_initialize_encoders(obs_output_t *output, uint32_t flags)
{
	const struct mutant_shape *m = current_shape;
	const char *func = "obs_output_initialize_encoders";

	if (!obs_output_valid(output, func))
		return false;
	if (m->active_first && active(output))
		return delay_active(output);
	if (!log_flag_encoded(output, func, false))
		return false;
	if (active(output))
		return m->active_false ? false : delay_active(output);

	uint32_t f = m->ignore_output_flags ? flags : output->info.flags;
	size_t audio_count = m->short_audio ? MAX_OUTPUT_AUDIO_ENCODERS - 1 : MAX_OUTPUT_AUDIO_ENCODERS;
	if (m->audio_first) {
		if ((f & OBS_OUTPUT_AUDIO) && !mutant_slots(output, output->audio_encoders, audio_count))
			return false;
		if ((f & OBS_OUTPUT_VIDEO) && !mutant_slots(output, output->video_encoders, MAX_OUTPUT_VIDEO_ENCODERS))
			return false;
		return true;
	}
	if ((f & OBS_OUTPUT_VIDEO) && !mutant_slots(output, output->video_encoders, MAX_OUTPUT_VIDEO_ENCODERS))
		return false;
	if ((f & OBS_OUTPUT_AUDIO) && !mutant_slots(output, output->audio_encoders, audio_count))
		return false;
	return true;
}

#define IE_MUTANTS 8

static const struct mutant_shape shapes[IE_MUTANTS] = {
	{.active_first = true}, {.active_false = true}, {.audio_first = true},         {.keep_going = true},
	{.no_error = true},     {.short_audio = true},  {.ignore_output_flags = true}, {.error_before_init = true},
};

typedef bool (*init_fn)(obs_output_t *output, uint32_t flags);

static void run(struct ie_log *log, init_fn fn, const struct ie_script *s)
{
	struct ie_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	state->output->context.name = "out-%s";
	state->output->info.flags = s->flags;
	os_atomic_set_bool(&state->output->active, s->active != 0);
	os_atomic_set_bool(&state->output->delay_active, s->delay_active != 0);
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		state->encoders[i] = calloc(1, sizeof(struct obs_encoder));
		if (!state->encoders[i])
			abort();
	}
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (s->video_slots & (1u << i))
			state->output->video_encoders[i] = state->encoders[i];
	}
	for (unsigned i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (s->audio_slots & (1u << i))
			state->output->audio_encoders[i] = state->encoders[MAX_OUTPUT_VIDEO_ENCODERS + i];
	}
	state->log = log;
	state->script = s;
	current_run = state;

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(ie_log_handler, NULL);
	bool result = fn(s->null ? NULL : state->output, s->call_flags);
	base_set_log_handler(saved_handler, saved_param);
	record(OP_RESULT, result, 0);

	current_run = NULL;
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS; i++)
		free(state->encoders[i]);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ie_log *x, const struct ie_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < IE_LOG_MAX ? x->count : IE_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ie_entry *a = &x->entries[i];
		const struct ie_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(init_fn expected, init_fn actual, const struct ie_script *s)
{
	struct ie_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > IE_LOG_MAX || logs[1].count > IE_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_initialize_encoders_probe(init_fn actual, const struct ie_script *script);
unsigned oracle_output_initialize_encoders_mutants(void);
unsigned oracle_output_initialize_encoders_mutant_probe(unsigned index, const struct ie_script *script);
void oracle_output_initialize_encoders_slots(size_t *out);

/* The original against the Rust export. */
unsigned oracle_output_initialize_encoders_probe(init_fn actual, const struct ie_script *script)
{
	return compare(oracle_obs_output_initialize_encoders, actual, script);
}

unsigned oracle_output_initialize_encoders_mutants(void)
{
	return IE_MUTANTS;
}

/* MAX_OUTPUT_VIDEO_ENCODERS and MAX_OUTPUT_AUDIO_ENCODERS. */
void oracle_output_initialize_encoders_slots(size_t *out)
{
	out[0] = MAX_OUTPUT_VIDEO_ENCODERS;
	out[1] = MAX_OUTPUT_AUDIO_ENCODERS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_initialize_encoders_mutant_probe(unsigned index, const struct ie_script *script)
{
	if (index >= IE_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_initialize_encoders, mutant_initialize_encoders, script);
	current_shape = NULL;
	return result;
}
