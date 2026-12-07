/* Tier 3 (#6259): the unchanged obs_output_remove_encoder() and
 * obs_output_remove_encoder_internal() of
 * libobs/obs-output-remove-encoder.c.h, renamed oracle_*, against the Rust
 * exports.
 *
 * Both run on the same real-layout output and encoders: NULL or not, active
 * or not, the encoder of any type, and each video and audio slot empty,
 * holding the encoder or holding another one. The exports reach them through
 * the production adapter (libobs/obs-output-remove-encoder-fields.c.h,
 * compiled here under its own names, the one definition of each step in the
 * oracle library). active() is obs-output.c.h's, copied. The original's type
 * gate is the C oracle_obs_output_slots_*_type_ok of oracle/output_slots.c,
 * so the whole original is C. obs_encoder_release() is a recording stand-in
 * shared by both: it records which encoder it is given and every slot as it
 * sees them. Every log line goes through a recording log handler, with its
 * level and formatted text; after the call the log gets every slot. Planted
 * mutants of the original run through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define RE_TLS __declspec(thread)
#else
#define RE_TLS _Thread_local
#endif

#define RE_LOG_MAX 24

enum re_op {
	OP_LOG = 1,
	OP_RELEASE,
	OP_STATE,
};

/* The call as the Rust test passes it. Bit i of a mask is slot i: the
 * doomed masks put the encoder there, the other masks (where the doomed bit
 * is clear) another encoder. */
struct re_script {
	uint8_t null;
	uint8_t active;
	/* 0: obs_output_remove_encoder_internal(), 1: obs_output_remove_encoder(). */
	uint8_t entry;
	uint8_t spare;
	uint16_t video_doomed;
	uint16_t video_other;
	uint16_t audio_doomed;
	uint16_t audio_other;
	int32_t encoder_type;
};

struct re_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct re_log {
	unsigned count;
	struct re_entry entries[RE_LOG_MAX];
};

struct re_run {
	struct re_log *log;
	struct obs_output *output;
	struct obs_encoder *doomed;
	struct obs_encoder *other;
};

static RE_TLS struct re_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct re_log *log = current_run->log;
	if (log->count < RE_LOG_MAX) {
		struct re_entry *e = &log->entries[log->count];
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
static void re_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void re_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	/* The original is renamed oracle_*: drop the prefix to compare the name
	 * the C logs in libobs. */
	char *found;
	while ((found = strstr(text, "oracle_")) != NULL)
		memmove(found, found + 7, strlen(found + 7) + 1);
	if (current_run)
		record(OP_LOG, level, text_hash(text));
}

/* 0: NULL, 1: the doomed encoder, 2: the other one, 3: anything else. */
static int64_t which(const struct obs_encoder *encoder)
{
	if (!encoder)
		return 0;
	if (encoder == current_run->doomed)
		return 1;
	if (encoder == current_run->other)
		return 2;
	return 3;
}

/* Every slot, two bits each: the video slots, then the audio slots. */
static int64_t slots_of(const struct obs_output *output)
{
	uint64_t bits = 0;
	unsigned shift = 0;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++, shift += 2)
		bits |= (uint64_t)which(output->video_encoders[i]) << shift;
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++, shift += 2)
		bits |= (uint64_t)which(output->audio_encoders[i]) << shift;
	return (int64_t)bits;
}

/* obs_encoder_release(), recorded for both sides. */
static void re_release(obs_encoder_t *encoder)
{
	record(OP_RELEASE, which(encoder), slots_of(current_run->output));
}

/* The unity-local helper of obs-output.c.h, copied. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

/* The production adapter the Rust exports call, under its real names. */
#define obs_encoder_release re_release
#include "libobs/obs-output-remove-encoder-fields.c.h"

/* The originals, with the C type gate of oracle/output_slots.c. */
bool oracle_obs_output_slots_video_type_ok(int encoder_type);
bool oracle_obs_output_slots_audio_type_ok(int encoder_type);
void oracle_obs_output_remove_encoder_internal(struct obs_output *output, struct obs_encoder *encoder);
void oracle_obs_output_remove_encoder(struct obs_output *output, struct obs_encoder *encoder);
#define obs_output_slots_video_type_ok oracle_obs_output_slots_video_type_ok
#define obs_output_slots_audio_type_ok oracle_obs_output_slots_audio_type_ok
#define obs_output_remove_encoder_internal oracle_obs_output_remove_encoder_internal
#define obs_output_remove_encoder oracle_obs_output_remove_encoder
#include "libobs/obs-output-remove-encoder.c.h"
#undef obs_output_remove_encoder
#undef obs_output_remove_encoder_internal

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_active_gate;
	bool internal_checks_active;
	bool release_before_clear;
	bool stops_at_first;
	bool no_release;
	bool no_clear;
	bool walks_both;
	bool audio_skips_last;
	bool video_walks_audio;
	bool neither_walks_video;
	bool skips_slot_zero;
	bool wrong_internal_name;
};

static RE_TLS const struct mutant_shape *current_shape;

static void mutant_walk(obs_encoder_t **slots, size_t count, obs_encoder_t *encoder)
{
	const struct mutant_shape *m = current_shape;
	for (size_t i = m->skips_slot_zero ? 1 : 0; i < count; i++) {
		obs_encoder_t *held = slots[i];
		if (held == encoder) {
			if (m->release_before_clear)
				obs_encoder_release(held);
			if (!m->no_clear)
				slots[i] = NULL;
			if (!m->release_before_clear && !m->no_release)
				obs_encoder_release(held);
			if (m->stops_at_first)
				break;
		}
	}
}

static void mutant_internal(struct obs_output *output, struct obs_encoder *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (!obs_output_valid(output, m->wrong_internal_name ? "obs_output_remove_encoder"
							     : "obs_output_remove_encoder_internal"))
		return;
	if (m->internal_checks_active && active(output))
		return;

	int type = (int)encoder->info.type;
	bool video = obs_output_slots_video_type_ok(type);
	bool audio = obs_output_slots_audio_type_ok(type);
	if (m->neither_walks_video && !video && !audio)
		video = true;

	if (video) {
		if (m->video_walks_audio)
			mutant_walk(output->audio_encoders, MAX_OUTPUT_AUDIO_ENCODERS, encoder);
		else
			mutant_walk(output->video_encoders, MAX_OUTPUT_VIDEO_ENCODERS, encoder);
		if (!m->walks_both)
			return;
	}
	if (audio || m->walks_both)
		mutant_walk(output->audio_encoders,
			    m->audio_skips_last ? MAX_OUTPUT_AUDIO_ENCODERS - 1 : MAX_OUTPUT_AUDIO_ENCODERS, encoder);
}

static void mutant_public(struct obs_output *output, struct obs_encoder *encoder)
{
	if (!obs_output_valid(output, "obs_output_remove_encoder"))
		return;
	if (!current_shape->no_active_gate && active(output))
		return;

	mutant_internal(output, encoder);
}

#undef obs_output_slots_audio_type_ok
#undef obs_output_slots_video_type_ok
#undef obs_encoder_release

#define RE_MUTANTS 12

static const struct mutant_shape shapes[RE_MUTANTS] = {
	{.no_active_gate = true},       {.internal_checks_active = true},
	{.release_before_clear = true}, {.stops_at_first = true},
	{.no_release = true},           {.no_clear = true},
	{.walks_both = true},           {.audio_skips_last = true},
	{.video_walks_audio = true},    {.neither_walks_video = true},
	{.skips_slot_zero = true},      {.wrong_internal_name = true},
};

typedef void (*remove_fn)(struct obs_output *output, struct obs_encoder *encoder);

static void run(struct re_log *log, remove_fn fn, const struct re_script *s)
{
	struct re_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->output = calloc(1, sizeof(struct obs_output));
	state->doomed = calloc(1, sizeof(struct obs_encoder));
	state->other = calloc(1, sizeof(struct obs_encoder));
	if (!state->output || !state->doomed || !state->other)
		abort();
	state->log = log;
	current_run = state;

	struct obs_output *output = state->output;
	output->context.name = "out-%s";
	state->doomed->info.type = (enum obs_encoder_type)s->encoder_type;
	state->other->info.type = OBS_ENCODER_VIDEO;
	os_atomic_set_bool(&output->active, s->active != 0);
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (s->video_doomed & (1u << i))
			output->video_encoders[i] = state->doomed;
		else if (s->video_other & (1u << i))
			output->video_encoders[i] = state->other;
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (s->audio_doomed & (1u << i))
			output->audio_encoders[i] = state->doomed;
		else if (s->audio_other & (1u << i))
			output->audio_encoders[i] = state->other;
	}

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(re_log_handler, NULL);
	fn(s->null ? NULL : output, state->doomed);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_STATE, os_atomic_load_bool(&output->active), slots_of(output));

	current_run = NULL;
	free(state->other);
	free(state->doomed);
	free(state->output);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct re_log *x, const struct re_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < RE_LOG_MAX ? x->count : RE_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct re_entry *a = &x->entries[i];
		const struct re_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(remove_fn expected, remove_fn actual, const struct re_script *s)
{
	struct re_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > RE_LOG_MAX || logs[1].count > RE_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_remove_encoder_probe(remove_fn actual, const struct re_script *script);
unsigned oracle_output_remove_encoder_mutants(void);
unsigned oracle_output_remove_encoder_mutant_probe(unsigned index, const struct re_script *script);
size_t oracle_output_remove_encoder_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_output_remove_encoder_script_size(void)
{
	return sizeof(struct re_script);
}

/* The original of the script's entry against the Rust export `actual`. */
unsigned oracle_output_remove_encoder_probe(remove_fn actual, const struct re_script *script)
{
	remove_fn expected = script->entry ? oracle_obs_output_remove_encoder
					   : oracle_obs_output_remove_encoder_internal;
	return compare(expected, actual, script);
}

unsigned oracle_output_remove_encoder_mutants(void)
{
	return RE_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_remove_encoder_mutant_probe(unsigned index, const struct re_script *script)
{
	if (index >= RE_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	remove_fn expected = script->entry ? oracle_obs_output_remove_encoder
					   : oracle_obs_output_remove_encoder_internal;
	remove_fn mutant = script->entry ? mutant_public : mutant_internal;
	unsigned result = compare(expected, mutant, script);
	current_shape = NULL;
	return result;
}
