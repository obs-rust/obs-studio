/* Tier 3 (#6218): the unchanged obs_output_set_preferred_size2() of
 * libobs/obs-output-set-preferred-size2.c.h, renamed oracle_*, against the
 * Rust export.
 *
 * Both run on the same real-layout output and video encoders, with any
 * flags, active state, index, size and slot occupancy. The export reaches
 * them through the production adapter
 * (libobs/obs-output-set-preferred-size2-fields.c.h, compiled here under its
 * own names, the one definition of each step in the oracle library); the
 * original's slot rules are the original C of oracle/output_slots.c.
 * active(), flag_encoded() and log_flag_video() are obs-output.c.h's,
 * copied, and obs_output_get_name() is its unchanged body, so both sides log
 * the same. obs_encoder_set_scaled_size() is a recording stand-in shared by
 * both. Every log line goes through a recording log handler, with its level
 * and formatted text; after the call the log gets the output's scaled size
 * and its slots. Planted mutants of the original run through the same
 * probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define PS_TLS __declspec(thread)
#else
#define PS_TLS _Thread_local
#endif

#define PS_LOG_MAX 8
#define PS_INDEX_MAX 255

enum ps_op {
	OP_LOG = 1,
	OP_SCALE,
	OP_SCALED,
	OP_SLOTS,
};

/* The call as the Rust test passes it. */
struct ps_script {
	uint8_t null;
	uint8_t active;
	/* The index passed; PS_INDEX_MAX is SIZE_MAX. */
	uint8_t idx;
	uint8_t spare;
	/* Bit i: video slot i holds encoder i. */
	uint16_t slots;
	uint16_t spare2;
	uint32_t flags;
	uint32_t width;
	uint32_t height;
};

struct ps_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct ps_log {
	unsigned count;
	struct ps_entry entries[PS_LOG_MAX];
};

struct ps_run {
	struct ps_log *log;
	struct obs_output *output;
	struct obs_encoder *encoders[MAX_OUTPUT_VIDEO_ENCODERS];
};

static PS_TLS struct ps_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct ps_log *log = current_run->log;
	if (log->count < PS_LOG_MAX) {
		struct ps_entry *e = &log->entries[log->count];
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
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (encoder == current_run->encoders[i])
			return i + 1;
	}
	return 99;
}

static int64_t size_pair(uint32_t width, uint32_t height)
{
	return (int64_t)(((uint64_t)width << 31) ^ height);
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
static void ps_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void ps_log_handler(int level, const char *format, va_list args, void *param)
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

/* obs_encoder_set_scaled_size(), recorded for both sides. */
static void ps_scale(obs_encoder_t *encoder, uint32_t width, uint32_t height)
{
	record(OP_SCALE, encoder_index(encoder), size_pair(width, height));
}

/* obs_output_get_name()'s unchanged body over this oracle's real layout. */
static const char *ps_output_get_name(const obs_output_t *output)
{
	return obs_output_valid(output, "obs_output_get_name") ? output->context.name : NULL;
}

/* The unity-local helpers of obs-output.c.h, copied. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool flag_encoded(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
}

static inline bool flag_video(const struct obs_output *output)
{
	return (output->info.flags & OBS_OUTPUT_VIDEO) != 0;
}

static inline bool log_flag_video(const struct obs_output *output, const char *func_name)
{
	bool ret = flag_video(output);
	if (!ret)
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a non-video output", output->context.name,
		     func_name);
	return ret;
}

/* The production adapter the Rust export calls, under its real names. */
#define obs_output_get_name ps_output_get_name
#define obs_encoder_set_scaled_size ps_scale
#include "libobs/obs-output-set-preferred-size2-fields.c.h"

/* The original, with the original C slot rules (oracle/output_slots.c). */
bool oracle_obs_output_slots_video_slot(size_t idx);
bool oracle_obs_output_slots_default_index(size_t idx);
void oracle_obs_output_set_preferred_size2(obs_output_t *output, uint32_t width, uint32_t height, size_t idx);
#define obs_output_slots_video_slot oracle_obs_output_slots_video_slot
#define obs_output_slots_default_index oracle_obs_output_slots_default_index
#define obs_output_set_preferred_size2 oracle_obs_output_set_preferred_size2
#include "libobs/obs-output-set-preferred-size2.c.h"
#undef obs_output_set_preferred_size2
#undef obs_output_slots_default_index
#undef obs_output_slots_video_slot

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool active_first;
	bool index_first;
	bool no_warn;
	bool store_every_index;
	bool store_only_raw;
	bool scale_slot_zero;
	bool ignore_encoded;
	bool swap_size;
};

static PS_TLS const struct mutant_shape *current_shape;

static void mutant_set_preferred_size2(obs_output_t *output, uint32_t width, uint32_t height, size_t idx)
{
	const struct mutant_shape *m = current_shape;
	const char *func = "obs_output_set_preferred_size2";

	if (!obs_output_valid(output, func))
		return;
	if (m->index_first && idx >= MAX_OUTPUT_VIDEO_ENCODERS)
		return;
	if (!log_flag_video(output, func))
		return;
	if (m->active_first && active(output)) {
		blog(LOG_WARNING,
		     "output '%s': Cannot set the preferred "
		     "resolution while the output is active",
		     obs_output_get_name(output));
		return;
	}
	if (idx >= MAX_OUTPUT_VIDEO_ENCODERS)
		return;

	if (active(output)) {
		if (!m->no_warn)
			blog(LOG_WARNING,
			     "output '%s': Cannot set the preferred "
			     "resolution while the output is active",
			     obs_output_get_name(output));
		return;
	}

	bool store = m->store_every_index || idx == 0;
	if (m->store_only_raw && flag_encoded(output))
		store = false;
	if (store) {
		output->scaled_width = width;
		output->scaled_height = height;
	}

	if (m->ignore_encoded || flag_encoded(output)) {
		size_t slot = m->scale_slot_zero ? 0 : idx;
		if (output->video_encoders[slot]) {
			if (m->swap_size)
				obs_encoder_set_scaled_size(output->video_encoders[slot], height, width);
			else
				obs_encoder_set_scaled_size(output->video_encoders[slot], width, height);
		}
	}
}

#undef obs_encoder_set_scaled_size
#undef obs_output_get_name

#define PS_MUTANTS 8

static const struct mutant_shape shapes[PS_MUTANTS] = {
	{.active_first = true},   {.index_first = true},     {.no_warn = true},        {.store_every_index = true},
	{.store_only_raw = true}, {.scale_slot_zero = true}, {.ignore_encoded = true}, {.swap_size = true},
};

typedef void (*set_fn)(obs_output_t *output, uint32_t width, uint32_t height, size_t idx);

static void run(struct ps_log *log, set_fn fn, const struct ps_script *s)
{
	struct ps_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	if (!state->output)
		abort();
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		state->encoders[i] = calloc(1, sizeof(struct obs_encoder));
		if (!state->encoders[i])
			abort();
	}
	state->log = log;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	output->info.flags = s->flags;
	output->scaled_width = 37;
	output->scaled_height = 53;
	os_atomic_set_bool(&output->active, s->active != 0);
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		output->video_encoders[i] = (s->slots & (1u << i)) ? state->encoders[i] : NULL;
	size_t idx = s->idx == PS_INDEX_MAX ? SIZE_MAX : (size_t)s->idx;

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(ps_log_handler, NULL);
	fn(s->null ? NULL : output, s->width, s->height, idx);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_SCALED, output->scaled_width, output->scaled_height);
	int64_t slots = 0;
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		slots = slots * 100 + encoder_index(output->video_encoders[i]);
	record(OP_SLOTS, slots, 0);

	current_run = NULL;
	for (unsigned i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		free(state->encoders[i]);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ps_log *x, const struct ps_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < PS_LOG_MAX ? x->count : PS_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ps_entry *a = &x->entries[i];
		const struct ps_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(set_fn expected, set_fn actual, const struct ps_script *s)
{
	struct ps_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > PS_LOG_MAX || logs[1].count > PS_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_set_preferred_size2_probe(set_fn actual, const struct ps_script *script);
unsigned oracle_output_set_preferred_size2_mutants(void);
unsigned oracle_output_set_preferred_size2_mutant_probe(unsigned index, const struct ps_script *script);

/* The original against the Rust export. */
unsigned oracle_output_set_preferred_size2_probe(set_fn actual, const struct ps_script *script)
{
	return compare(oracle_obs_output_set_preferred_size2, actual, script);
}

unsigned oracle_output_set_preferred_size2_mutants(void)
{
	return PS_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_set_preferred_size2_mutant_probe(unsigned index, const struct ps_script *script)
{
	if (index >= PS_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_set_preferred_size2, mutant_set_preferred_size2, script);
	current_shape = NULL;
	return result;
}
