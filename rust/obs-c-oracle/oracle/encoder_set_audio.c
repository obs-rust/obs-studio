/* Tier 3 (#5653): the unchanged obs_encoder_set_audio() of
 * libobs/obs-encoder-set-audio.c.h, renamed oracle_obs_encoder_set_audio(),
 * against the Rust export.
 *
 * Both run on the same real-layout encoder, through the same recording
 * stand-ins for audio_output_get_sample_rate() and obs_encoder_get_name();
 * the export reaches them through the production adapter
 * (libobs/obs-encoder-set-audio-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). Every log
 * line goes through a recording log handler, with its level and formatted
 * text. Each stand-in call is logged with its arguments and the encoder's
 * media at that moment; after the call the log gets the encoder's fields.
 * Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SA_TLS __declspec(thread)
#else
#define SA_TLS _Thread_local
#endif

#define SA_LOG_MAX 16
#define SA_AUDIOS 4

enum sa_op {
	OP_RATE = 1,
	OP_NAME,
	OP_LOG,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct sa_script {
	/* A NULL encoder. */
	uint8_t null;
	/* info.type. */
	int32_t kind;
	uint8_t active;
	uint8_t initialized;
	/* The media before the call and the audio passed: 0 NULL, 1 to 3. */
	uint8_t old_media;
	uint8_t next;
	/* Audio 3's sample rate. */
	uint32_t rate;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 10 + i audio i, 99
 * anything else. A log line's text as a hash. */
struct sa_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	int64_t c;
	int64_t d;
};

struct sa_log {
	unsigned count;
	struct sa_entry entries[SA_LOG_MAX];
};

struct sa_run {
	struct sa_log *log;
	struct obs_encoder *encoder;
	uint32_t rates[SA_AUDIOS];
	/* Stand-in audio_t objects: only their addresses are used. */
	char audios[SA_AUDIOS];
};

static SA_TLS struct sa_run *current_run;

static unsigned which(const void *ptr)
{
	struct sa_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	for (unsigned i = 0; i < SA_AUDIOS; i++) {
		if (ptr == &run->audios[i])
			return 10 + i;
	}
	return 99;
}

static void record(unsigned op, const void *a, const void *b, int64_t c, int64_t d)
{
	struct sa_log *log = current_run->log;
	if (log->count < SA_LOG_MAX) {
		struct sa_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = c;
		e->d = d;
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
static void sa_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void sa_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	if (current_run)
		record(OP_LOG, NULL, NULL, level, text_hash(text));
}

/* The stand-ins both sides call. */
uint32_t sa_rate(const audio_t *audio);
const char *sa_name(const obs_encoder_t *encoder);

uint32_t sa_rate(const audio_t *audio)
{
	struct sa_run *run = current_run;
	record(OP_RATE, audio, run->encoder->media, run->encoder->timebase_num, run->encoder->timebase_den);
	for (unsigned i = 0; i < SA_AUDIOS; i++) {
		if ((const void *)audio == &run->audios[i])
			return run->rates[i];
	}
	return 0;
}

const char *sa_name(const obs_encoder_t *encoder)
{
	record(OP_NAME, encoder, current_run->encoder->media, 0, 0);
	return encoder ? encoder->context.name : NULL;
}

/* The production adapter the Rust export calls, under its real names. */
#define audio_output_get_sample_rate sa_rate
#define obs_encoder_get_name sa_name
#include "libobs/obs-encoder-set-audio-fields.c.h"

/* The original. */
void oracle_obs_encoder_set_audio(obs_encoder_t *encoder, audio_t *audio);
#define obs_encoder_set_audio oracle_obs_encoder_set_audio
#include "libobs/obs-encoder-set-audio.c.h"
#undef obs_encoder_set_audio

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool active_first;
	bool no_active;
	bool initialized_refuses;
	bool rate_before_media;
	bool swap_timebase;
	bool keep_media;
	bool keep_timebase;
	bool old_rate;
	bool no_name;
	bool video_message;
};

static SA_TLS const struct mutant_shape *current_shape;

static void mutant_set(obs_encoder_t *encoder, audio_t *audio)
{
	const struct mutant_shape *m = current_shape;
	if (!obs_encoder_valid(encoder, "obs_encoder_set_audio"))
		return;
	bool not_audio = obs_encoder_bind_not_audio((int)encoder->info.type);
	bool active = os_atomic_load_bool(&encoder->active);
	const char *name = NULL;
	if (m->active_first && active) {
		name = m->no_name ? "" : sa_name(encoder);
		blog(LOG_WARNING, "encoder '%s': Cannot apply a new audio_t object while the encoder is active", name);
		return;
	}
	if (not_audio) {
		name = m->no_name ? "" : sa_name(encoder);
		if (m->video_message)
			blog(LOG_WARNING, "obs_encoder_set_audio: encoder '%s' is not a video encoder", name);
		else
			blog(LOG_WARNING, "obs_encoder_set_audio: encoder '%s' is not an audio encoder", name);
		return;
	}
	if (active && !m->no_active) {
		name = m->no_name ? "" : sa_name(encoder);
		blog(LOG_WARNING, "encoder '%s': Cannot apply a new audio_t object while the encoder is active", name);
		return;
	}
	if (m->initialized_refuses && encoder->initialized) {
		name = m->no_name ? "" : sa_name(encoder);
		blog(LOG_WARNING,
		     "encoder '%s': Cannot apply a new audio_t object after the encoder has been initialized", name);
		return;
	}

	struct obs_encoder_bind_timebase timebase;
	if (audio) {
		audio_t *old = encoder->media;
		uint32_t rate = 0;
		if (m->rate_before_media)
			rate = sa_rate(audio);
		encoder->media = audio;
		if (!m->rate_before_media)
			rate = sa_rate(m->old_rate && old ? old : audio);
		timebase = obs_encoder_bind_audio_timebase(true, rate);
		encoder->timebase_num = m->swap_timebase ? timebase.den : timebase.num;
		encoder->timebase_den = m->swap_timebase ? timebase.num : timebase.den;
	} else {
		if (!m->keep_media)
			encoder->media = NULL;
		timebase = obs_encoder_bind_audio_timebase(false, 0);
		if (!m->keep_timebase) {
			encoder->timebase_num = timebase.num;
			encoder->timebase_den = timebase.den;
		}
	}
}

#define SA_MUTANTS 10

static const struct mutant_shape shapes[SA_MUTANTS] = {
	{.active_first = true},  {.no_active = true},     {.initialized_refuses = true}, {.rate_before_media = true},
	{.swap_timebase = true}, {.keep_media = true},    {.keep_timebase = true},       {.old_rate = true},
	{.no_name = true},       {.video_message = true},
};

typedef void (*set_fn)(obs_encoder_t *encoder, audio_t *audio);

static void run(struct sa_log *log, set_fn fn, const struct sa_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct sa_run *state = calloc(1, sizeof(*state));
	if (!encoder || !state)
		abort();
	state->log = log;
	state->encoder = encoder;
	state->rates[1] = 48000;
	state->rates[2] = 44100;
	state->rates[3] = s->rate;
	current_run = state;

	encoder->context.name = "audio-%s";
	encoder->info.type = (enum obs_encoder_type)s->kind;
	encoder->orig_info.type = s->kind == OBS_ENCODER_AUDIO ? OBS_ENCODER_VIDEO : OBS_ENCODER_AUDIO;
	os_atomic_set_bool(&encoder->active, s->active != 0);
	encoder->initialized = s->initialized != 0;
	encoder->timebase_num = 7;
	encoder->timebase_den = 90000;
	encoder->samplerate = 32000;
	encoder->mixer_idx = 3;
	unsigned old = s->old_media < SA_AUDIOS ? s->old_media : 0;
	unsigned next = s->next < SA_AUDIOS ? s->next : 0;
	encoder->media = old ? (audio_t *)&state->audios[old] : NULL;

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(sa_log_handler, NULL);
	fn(s->null ? NULL : encoder, next ? (audio_t *)&state->audios[next] : NULL);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_FIELDS, encoder->media, NULL, encoder->timebase_num, encoder->timebase_den);
	record(OP_FIELDS, NULL, NULL,
	       (int64_t)encoder->info.type * 1000 + (os_atomic_load_bool(&encoder->active) ? 100 : 0) +
		       (encoder->initialized ? 10 : 0),
	       (int64_t)encoder->samplerate * 100 + (int64_t)encoder->mixer_idx);

	current_run = NULL;
	free(state);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sa_log *x, const struct sa_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SA_LOG_MAX ? x->count : SA_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sa_entry *a = &x->entries[i];
		const struct sa_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(set_fn expected, set_fn actual, const struct sa_script *s)
{
	struct sa_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SA_LOG_MAX || logs[1].count > SA_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_set_audio_probe(set_fn set, const struct sa_script *script);
unsigned oracle_encoder_set_audio_mutants(void);
unsigned oracle_encoder_set_audio_mutant_probe(unsigned index, const struct sa_script *script);

/* The original against `set`, the Rust export. */
unsigned oracle_encoder_set_audio_probe(set_fn set, const struct sa_script *script)
{
	return compare(oracle_obs_encoder_set_audio, set, script);
}

unsigned oracle_encoder_set_audio_mutants(void)
{
	return SA_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_set_audio_mutant_probe(unsigned index, const struct sa_script *script)
{
	if (index >= SA_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_set_audio, mutant_set, script);
	current_shape = NULL;
	return result;
}
