/* Tier 3 (#5655): the unchanged obs_output_audio() of
 * libobs/obs-output-audio.c.h, renamed oracle_obs_output_audio(), against the
 * Rust export.
 *
 * Both run on the same real-layout output and encoders, through the same
 * recording stand-ins for flag_encoded(), get_first_audio_encoder_index()
 * and obs_encoder_audio(); the export reaches them through the production
 * adapter (libobs/obs-output-audio-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). Every log
 * line goes through a recording log handler, with its level and formatted
 * text. Each stand-in call is logged with its arguments; after the call the
 * log gets the result and the output's fields. Planted mutants of the
 * original run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define OA_TLS __declspec(thread)
#else
#define OA_TLS _Thread_local
#endif

#define OA_LOG_MAX 16
#define OA_AUDIOS 4

enum oa_op {
	OP_ENCODED = 1,
	OP_FIRST,
	OP_ENCODER_AUDIO,
	OP_LOG,
	OP_RESULT,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct oa_script {
	/* A NULL output. */
	uint8_t null;
	/* info.flags. */
	uint32_t flags;
	/* The output's own audio: 0 NULL, 1 to 3. */
	uint8_t own;
	/* Bit i: audio slot i holds encoder i. */
	uint8_t occupied;
	/* Encoder i's media, 2 bits each: 0 NULL, 1 to 3. */
	uint16_t media;
};

/* Each pointer as an index: 0 NULL, 1 the output, 10 + i audio i, 20 + i
 * encoder i, 99 anything else. A log line's text as a hash. */
struct oa_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	int64_t c;
};

struct oa_log {
	unsigned count;
	struct oa_entry entries[OA_LOG_MAX];
};

struct oa_run {
	struct oa_log *log;
	struct obs_output *output;
	struct obs_encoder encoders[MAX_OUTPUT_AUDIO_ENCODERS];
	/* Stand-in audio_t objects: only their addresses are used. */
	char audios[OA_AUDIOS];
};

static OA_TLS struct oa_run *current_run;

static unsigned which(const void *ptr)
{
	struct oa_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->output)
		return 1;
	for (unsigned i = 0; i < OA_AUDIOS; i++) {
		if (ptr == &run->audios[i])
			return 10 + i;
	}
	for (unsigned i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (ptr == &run->encoders[i])
			return 20 + i;
	}
	return 99;
}

static void record(unsigned op, const void *a, const void *b, int64_t c)
{
	struct oa_log *log = current_run->log;
	if (log->count < OA_LOG_MAX) {
		struct oa_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = c;
	}
	log->count++;
}

/* FNV-1a. */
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
static void oa_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void oa_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	if (current_run)
		record(OP_LOG, NULL, NULL, (int64_t)level * 0x10000 + (text_hash(text) & 0xffff));
}

/* The stand-ins both sides call: the unity-local helpers of obs-output.c.h
 * and obs_encoder_audio(). */
static inline bool flag_encoded(const struct obs_output *output)
{
	record(OP_ENCODED, output, NULL, output->info.flags);
	return (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
}

static bool get_first_audio_encoder_index(const struct obs_output *output, size_t *index)
{
	record(OP_FIRST, output, NULL, 0);
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (output->audio_encoders[i]) {
			*index = i;
			return true;
		}
	}
	return false;
}

audio_t *oa_encoder_audio(const obs_encoder_t *encoder);
audio_t *oa_encoder_audio(const obs_encoder_t *encoder)
{
	record(OP_ENCODER_AUDIO, encoder, encoder ? encoder->media : NULL, 0);
	return encoder ? encoder->media : NULL;
}

/* The production adapter the Rust export calls, under its real names. */
#define obs_encoder_audio oa_encoder_audio
#include "libobs/obs-output-audio-fields.c.h"

/* The original. */
audio_t *oracle_obs_output_audio(const obs_output_t *output);
#define obs_output_audio oracle_obs_output_audio
#include "libobs/obs-output-audio.c.h"
#undef obs_output_audio

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_valid;
	bool ignore_encoded;
	bool invert_encoded;
	bool own_when_no_slot;
	bool skip_empty_media;
	bool last_slot;
	bool raw_null;
	bool own_when_no_media;
};

static OA_TLS const struct mutant_shape *current_shape;

static audio_t *mutant_audio(const obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;
	if (m->no_valid) {
		if (!output)
			return NULL;
	} else if (!obs_output_valid(output, "obs_output_audio")) {
		return NULL;
	}

	bool encoded = m->ignore_encoded ? true : flag_encoded(output);
	if (m->invert_encoded)
		encoded = !encoded;
	if (!encoded)
		return m->raw_null ? NULL : output->audio;

	size_t idx;
	if (!get_first_audio_encoder_index(output, &idx))
		return m->own_when_no_slot ? output->audio : NULL;
	if (m->last_slot) {
		for (size_t i = MAX_OUTPUT_AUDIO_ENCODERS; i-- > 0;) {
			if (output->audio_encoders[i]) {
				idx = i;
				break;
			}
		}
	}
	audio_t *audio = oa_encoder_audio(output->audio_encoders[idx]);
	if (!audio && m->skip_empty_media) {
		for (size_t i = idx + 1; i < MAX_OUTPUT_AUDIO_ENCODERS && !audio; i++) {
			if (output->audio_encoders[i])
				audio = oa_encoder_audio(output->audio_encoders[i]);
		}
	}
	if (!audio && m->own_when_no_media)
		return output->audio;
	return audio;
}

#define OA_MUTANTS 8

static const struct mutant_shape shapes[OA_MUTANTS] = {
	{.no_valid = true},         {.ignore_encoded = true}, {.invert_encoded = true}, {.own_when_no_slot = true},
	{.skip_empty_media = true}, {.last_slot = true},      {.raw_null = true},       {.own_when_no_media = true},
};

typedef audio_t *(*audio_fn)(const obs_output_t *output);

static audio_t *audio_of(struct oa_run *state, unsigned index)
{
	index &= 3;
	return index ? (audio_t *)&state->audios[index] : NULL;
}

static void run(struct oa_log *log, audio_fn fn, const struct oa_script *s)
{
	struct obs_output *output = calloc(1, sizeof(*output));
	struct oa_run *state = calloc(1, sizeof(*state));
	if (!output || !state)
		abort();
	state->log = log;
	state->output = output;
	current_run = state;

	output->context.name = "output-%s";
	output->info.flags = s->flags;
	output->audio = audio_of(state, s->own);
	output->mixer_mask = 5;
	for (unsigned i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		state->encoders[i].info.type = OBS_ENCODER_AUDIO;
		state->encoders[i].media = audio_of(state, (unsigned)(s->media >> (2 * i)));
		if (s->occupied & (1u << i))
			output->audio_encoders[i] = &state->encoders[i];
	}

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(oa_log_handler, NULL);
	audio_t *result = fn(s->null ? NULL : output);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_RESULT, result, NULL, 0);
	int64_t slots = 0;
	for (unsigned i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		slots = slots * 32 + which(output->audio_encoders[i]);
	record(OP_FIELDS, output->audio, NULL, slots);
	int64_t media = 0;
	for (unsigned i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		media = media * 32 + which(state->encoders[i].media);
	record(OP_FIELDS, NULL, NULL,
	       media * 0x100000000LL + (int64_t)output->info.flags * 16 + (int64_t)output->mixer_mask);

	current_run = NULL;
	free(state);
	free(output);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct oa_log *x, const struct oa_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < OA_LOG_MAX ? x->count : OA_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct oa_entry *a = &x->entries[i];
		const struct oa_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(audio_fn expected, audio_fn actual, const struct oa_script *s)
{
	struct oa_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > OA_LOG_MAX || logs[1].count > OA_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_audio_probe(audio_fn fn, const struct oa_script *script);
unsigned oracle_output_audio_mutants(void);
unsigned oracle_output_audio_mutant_probe(unsigned index, const struct oa_script *script);

/* The original against `fn`, the Rust export. */
unsigned oracle_output_audio_probe(audio_fn fn, const struct oa_script *script)
{
	return compare(oracle_obs_output_audio, fn, script);
}

unsigned oracle_output_audio_mutants(void)
{
	return OA_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_audio_mutant_probe(unsigned index, const struct oa_script *script)
{
	if (index >= OA_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_output_audio, mutant_audio, script);
	current_shape = NULL;
	return result;
}
