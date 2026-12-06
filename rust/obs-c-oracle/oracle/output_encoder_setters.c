/* Tier 3 (#6200): the unchanged obs_output_set_video_encoder2(),
 * obs_output_set_video_encoder() and obs_output_set_audio_encoder() of
 * libobs/obs-output-set-video-encoder.c.h and
 * libobs/obs-output-set-audio-encoder.c.h, renamed oracle_*, against the
 * Rust exports.
 *
 * Both run on the same real-layout output and encoders, through the same
 * recording stand-ins for obs_encoder_remove_output(), obs_encoder_release(),
 * obs_encoder_get_ref() (NULL for an encoder the script marks as being
 * destroyed), obs_encoder_add_output(), obs_encoder_set_scaled_size() and
 * the caption track helpers; the exports reach them through the production
 * adapter (libobs/obs-output-encoder-setters-fields.c.h, compiled here under
 * its own names, the one definition of each step in the oracle library).
 * active() and the log_flag_*() checks are obs-output.c.h's, copied, so
 * both sides log the same. Every log line goes through a recording log
 * handler, with its level and formatted text. Each stand-in call is logged
 * with its arguments and the output's slots and caption tracks at that
 * moment; after the call the log gets the slots, the tracks and the scaled
 * size. Planted mutants of the original run through the same probe. No
 * intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define ES_TLS __declspec(thread)
#else
#define ES_TLS _Thread_local
#endif

#define ES_LOG_MAX 40
#define ES_ENCODERS 4
#define ES_TRACKS 8

enum es_op {
	OP_REMOVE = 1,
	OP_RELEASE,
	OP_GET_REF,
	OP_ADD,
	OP_SCALED,
	OP_DESTROY_TRACK,
	OP_CREATE_TRACK,
	OP_LOG,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct es_script {
	/* 0 obs_output_set_video_encoder(), 1 _video_encoder2(), 2
	 * obs_output_set_audio_encoder(). */
	uint8_t entry;
	/* A NULL output. */
	uint8_t null;
	uint8_t active;
	/* The encoder passed and the one in the slot before: 0 NULL, else
	 * encoder 1 to 4 (1 and 2 video, 3 audio, 4 of type kind4). */
	uint8_t next;
	uint8_t old;
	/* Bit i: encoder i + 1 is being destroyed. */
	uint8_t dying;
	/* The slot has a caption track before the call. */
	uint8_t caption;
	uint32_t flags;
	int32_t kind4;
	uint64_t idx;
	uint32_t scaled_width;
	uint32_t scaled_height;
};

/* Each pointer as an index: 0 NULL, 1 the output, 10 + i encoder i, 20 + i
 * caption track i, 99 anything else. A log line's text as a hash. */
struct es_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	int64_t c;
	int64_t d;
};

struct es_log {
	unsigned count;
	struct es_entry entries[ES_LOG_MAX];
};

struct es_run {
	struct es_log *log;
	struct obs_output *output;
	struct obs_encoder *encoders[ES_ENCODERS + 1];
	/* Stand-in caption tracks: only their addresses are used. */
	char tracks[ES_TRACKS];
	unsigned made;
	uint8_t dying;
};

static ES_TLS struct es_run *current_run;

static unsigned which(const void *ptr)
{
	struct es_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->output)
		return 1;
	for (unsigned i = 1; i <= ES_ENCODERS; i++) {
		if (ptr == run->encoders[i])
			return 10 + i;
	}
	for (unsigned i = 0; i < ES_TRACKS; i++) {
		if (ptr == &run->tracks[i])
			return 20 + i;
	}
	return 99;
}

/* FNV-1a over the output's slots and caption tracks, as indexes. */
static int64_t output_state(void)
{
	struct obs_output *output = current_run->output;
	uint64_t hash = UINT64_C(1469598103934665603);
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		hash ^= which(output->video_encoders[i]);
		hash *= UINT64_C(1099511628211);
		hash ^= which(output->caption_tracks[i]);
		hash *= UINT64_C(1099511628211);
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		hash ^= which(output->audio_encoders[i]);
		hash *= UINT64_C(1099511628211);
	}
	return (int64_t)(hash >> 1);
}

static void record(unsigned op, const void *a, const void *b, int64_t c, int64_t d)
{
	struct es_log *log = current_run->log;
	if (log->count < ES_LOG_MAX) {
		struct es_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = c;
		e->d = d;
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
static void es_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void es_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	/* The originals are renamed oracle_*, so their __func__ is too: drop
	 * the prefix to compare the names the C logs in libobs. */
	char *found;
	while ((found = strstr(text, "oracle_")) != NULL)
		memmove(found, found + 7, strlen(found + 7) + 1);
	if (current_run)
		record(OP_LOG, NULL, NULL, level, text_hash(text));
}

/* The stand-ins both sides call. */
void es_remove(obs_encoder_t *encoder, obs_output_t *output);
void es_release(obs_encoder_t *encoder);
obs_encoder_t *es_get_ref(obs_encoder_t *encoder);
void es_add(obs_encoder_t *encoder, obs_output_t *output);
void es_scaled(obs_encoder_t *encoder, uint32_t width, uint32_t height);

void es_remove(obs_encoder_t *encoder, obs_output_t *output)
{
	record(OP_REMOVE, encoder, output, 0, output_state());
}

void es_release(obs_encoder_t *encoder)
{
	record(OP_RELEASE, encoder, NULL, 0, output_state());
}

obs_encoder_t *es_get_ref(obs_encoder_t *encoder)
{
	record(OP_GET_REF, encoder, NULL, 0, output_state());
	unsigned index = which(encoder);
	if (index > 10 && index <= 10 + ES_ENCODERS && (current_run->dying & (1u << (index - 11))))
		return NULL;
	return encoder;
}

void es_add(obs_encoder_t *encoder, obs_output_t *output)
{
	record(OP_ADD, encoder, output, 0, output_state());
}

void es_scaled(obs_encoder_t *encoder, uint32_t width, uint32_t height)
{
	record(OP_SCALED, encoder, NULL, (int64_t)width * 100000 + height, output_state());
}

/* The unity-local helpers of obs-output.c.h: active() and the flag checks
 * copied, the caption tracks as recording stand-ins. */
static inline bool active(const struct obs_output *output)
{
	return os_atomic_load_bool(&output->active);
}

static inline bool log_flag_encoded(const struct obs_output *output, const char *func_name, bool inverse_log)
{
	const char *prefix = inverse_log ? "n encoded" : " raw";
	bool ret = (output->info.flags & OBS_OUTPUT_ENCODED) != 0;
	if ((!inverse_log && !ret) || (inverse_log && ret))
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a%s output", output->context.name, func_name,
		     prefix);
	return ret;
}

static inline bool log_flag_video(const struct obs_output *output, const char *func_name)
{
	bool ret = (output->info.flags & OBS_OUTPUT_VIDEO) != 0;
	if (!ret)
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a non-video output", output->context.name,
		     func_name);
	return ret;
}

static inline bool log_flag_audio(const struct obs_output *output, const char *func_name)
{
	bool ret = (output->info.flags & OBS_OUTPUT_AUDIO) != 0;
	if (!ret)
		blog(LOG_WARNING, "Output '%s': Tried to use %s on a non-audio output", output->context.name,
		     func_name);
	return ret;
}

static void destroy_caption_track(struct caption_track_data **ctrack_ptr)
{
	record(OP_DESTROY_TRACK, ctrack_ptr ? *ctrack_ptr : NULL, NULL, 0, output_state());
	if (ctrack_ptr)
		*ctrack_ptr = NULL;
}

static struct caption_track_data *create_caption_track(void)
{
	struct es_run *run = current_run;
	record(OP_CREATE_TRACK, NULL, NULL, 0, output_state());
	unsigned track = ++run->made;
	return track < ES_TRACKS ? (struct caption_track_data *)&run->tracks[track] : NULL;
}

/* The production adapter the Rust exports call, under its real names. */
#define obs_encoder_remove_output es_remove
#define obs_encoder_release es_release
#define obs_encoder_get_ref es_get_ref
#define obs_encoder_add_output es_add
#define obs_encoder_set_scaled_size es_scaled
#include "libobs/obs-output-encoder-setters-fields.c.h"

/* The originals. */
void oracle_obs_output_set_video_encoder2(obs_output_t *output, obs_encoder_t *encoder, size_t idx);
void oracle_obs_output_set_video_encoder(obs_output_t *output, obs_encoder_t *encoder);
void oracle_obs_output_set_audio_encoder(obs_output_t *output, obs_encoder_t *encoder, size_t idx);
#define obs_output_set_video_encoder2 oracle_obs_output_set_video_encoder2
#define obs_output_set_video_encoder oracle_obs_output_set_video_encoder
#define obs_output_set_audio_encoder oracle_obs_output_set_audio_encoder
#include "libobs/obs-output-set-video-encoder.c.h"
#include "libobs/obs-output-set-audio-encoder.c.h"
#undef obs_output_set_audio_encoder
#undef obs_output_set_video_encoder
#undef obs_output_set_video_encoder2

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool active_first;
	bool index_first;
	bool type_null_too;
	bool no_identity;
	bool release_first;
	bool store_argument;
	bool caption_on_argument;
	bool no_destroy_track;
	bool either_axis;
	bool size_every_index;
	bool no_flag_kind;
};

static ES_TLS const struct mutant_shape *current_shape;

static void mutant_set(obs_output_t *output, obs_encoder_t *encoder, size_t idx, bool video)
{
	const struct mutant_shape *m = current_shape;
	const char *func = video ? "obs_output_set_video_encoder2" : "obs_output_set_audio_encoder";
	obs_encoder_t **slots = NULL;

	if (!obs_output_valid(output, func))
		return;
	if (!log_flag_encoded(output, func, false))
		return;
	if (!m->no_flag_kind && !(video ? log_flag_video(output, func) : log_flag_audio(output, func)))
		return;
	if (m->index_first && !(video ? obs_output_slots_video_index_ok(output->info.flags, idx)
				      : obs_output_slots_audio_index_ok(output->info.flags, idx)))
		return;
	if (m->active_first && active(output)) {
		blog(LOG_WARNING, "%s: tried to set encoder while the output is still active!", func);
		return;
	}
	if ((encoder || m->type_null_too) &&
	    !(video ? obs_output_slots_video_type_ok(encoder ? (int)encoder->info.type : -1)
		    : obs_output_slots_audio_type_ok(encoder ? (int)encoder->info.type : -1))) {
		blog(LOG_WARNING, video ? "obs_output_set_video_encoder: encoder passed is not a video encoder"
					: "obs_output_set_audio_encoder: encoder passed is not an audio encoder");
		return;
	}
	if (active(output)) {
		if (video)
			blog(LOG_WARNING,
			     "%s: tried to set video encoder on output \"%s\" "
			     "while the output is still active!",
			     func, output->context.name);
		else
			blog(LOG_WARNING,
			     "%s: tried to set audio encoder %d on output \"%s\" "
			     "while the output is still active!",
			     func, (int)idx, output->context.name);
		return;
	}
	if (!(video ? obs_output_slots_video_index_ok(output->info.flags, idx)
		    : obs_output_slots_audio_index_ok(output->info.flags, idx)))
		return;

	slots = video ? output->video_encoders : output->audio_encoders;
	if (!m->no_identity && slots[idx] == encoder)
		return;

	if (m->release_first) {
		es_release(slots[idx]);
		es_remove(slots[idx], output);
	} else {
		es_remove(slots[idx], output);
		es_release(slots[idx]);
	}
	obs_encoder_t *ref = es_get_ref(encoder);
	slots[idx] = m->store_argument ? encoder : ref;
	es_add(slots[idx], output);

	if (!video)
		return;

	if (!m->no_destroy_track)
		destroy_caption_track(&output->caption_tracks[idx]);
	if (m->caption_on_argument ? encoder != NULL : slots[idx] != NULL)
		output->caption_tracks[idx] = create_caption_track();
	else
		output->caption_tracks[idx] = NULL;

	if ((m->size_every_index || idx == 0) && slots[idx]) {
		bool w = output->scaled_width != 0;
		bool h = output->scaled_height != 0;
		if (m->either_axis ? (w || h) : (w && h))
			es_scaled(slots[idx], output->scaled_width, output->scaled_height);
	}
}

static void mutant_video2(obs_output_t *output, obs_encoder_t *encoder, size_t idx)
{
	mutant_set(output, encoder, idx, true);
}

static void mutant_video(obs_output_t *output, obs_encoder_t *encoder)
{
	if (!obs_output_valid(output, "obs_output_set_video_encoder"))
		return;
	mutant_set(output, encoder, 0, true);
}

static void mutant_audio(obs_output_t *output, obs_encoder_t *encoder, size_t idx)
{
	mutant_set(output, encoder, idx, false);
}

#define ES_MUTANTS 11

static const struct mutant_shape shapes[ES_MUTANTS] = {
	{.active_first = true},  {.index_first = true},      {.type_null_too = true},       {.no_identity = true},
	{.release_first = true}, {.store_argument = true},   {.caption_on_argument = true}, {.no_destroy_track = true},
	{.either_axis = true},   {.size_every_index = true}, {.no_flag_kind = true},
};

typedef void (*set_fn)(obs_output_t *output, obs_encoder_t *encoder);
typedef void (*set_idx_fn)(obs_output_t *output, obs_encoder_t *encoder, size_t idx);

struct es_fns {
	set_fn video;
	set_idx_fn video2;
	set_idx_fn audio;
};

static void run(struct es_log *log, const struct es_fns *fns, const struct es_script *s)
{
	struct obs_output *output = calloc(1, sizeof(*output));
	struct es_run *state = calloc(1, sizeof(*state));
	if (!output || !state)
		abort();
	for (unsigned i = 1; i <= ES_ENCODERS; i++) {
		state->encoders[i] = calloc(1, sizeof(struct obs_encoder));
		if (!state->encoders[i])
			abort();
	}
	state->encoders[1]->info.type = OBS_ENCODER_VIDEO;
	state->encoders[2]->info.type = OBS_ENCODER_VIDEO;
	state->encoders[3]->info.type = OBS_ENCODER_AUDIO;
	state->encoders[4]->info.type = (enum obs_encoder_type)s->kind4;
	state->log = log;
	state->output = output;
	state->dying = s->dying;
	current_run = state;

	output->context.name = "out-%s";
	output->info.flags = s->flags;
	os_atomic_set_bool(&output->active, s->active != 0);
	output->scaled_width = s->scaled_width;
	output->scaled_height = s->scaled_height;

	bool video = s->entry != 2;
	size_t idx = s->entry == 0 ? 0 : (size_t)s->idx;
	size_t count = video ? MAX_OUTPUT_VIDEO_ENCODERS : MAX_OUTPUT_AUDIO_ENCODERS;
	size_t at = idx < count ? idx : 0;
	obs_encoder_t *old = s->old && s->old <= ES_ENCODERS ? state->encoders[s->old] : NULL;
	obs_encoder_t *next = s->next && s->next <= ES_ENCODERS ? state->encoders[s->next] : NULL;
	if (video) {
		output->video_encoders[at] = old;
		if (s->caption)
			output->caption_tracks[at] = (struct caption_track_data *)&state->tracks[0];
	} else {
		output->audio_encoders[at] = old;
	}

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(es_log_handler, NULL);
	obs_output_t *target = s->null ? NULL : output;
	switch (s->entry) {
	case 0:
		fns->video(target, next);
		break;
	case 1:
		fns->video2(target, next, idx);
		break;
	default:
		fns->audio(target, next, idx);
		break;
	}
	base_set_log_handler(saved_handler, saved_param);

	record(OP_FIELDS, NULL, NULL, output_state(), (int64_t)output->scaled_width * 100000 + output->scaled_height);

	current_run = NULL;
	for (unsigned i = 1; i <= ES_ENCODERS; i++)
		free(state->encoders[i]);
	free(state);
	free(output);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct es_log *x, const struct es_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < ES_LOG_MAX ? x->count : ES_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct es_entry *a = &x->entries[i];
		const struct es_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(const struct es_fns *expected, const struct es_fns *actual, const struct es_script *s)
{
	struct es_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > ES_LOG_MAX || logs[1].count > ES_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

static const struct es_fns originals = {
	oracle_obs_output_set_video_encoder,
	oracle_obs_output_set_video_encoder2,
	oracle_obs_output_set_audio_encoder,
};

static const struct es_fns mutants = {mutant_video, mutant_video2, mutant_audio};

unsigned oracle_output_encoder_setters_probe(set_fn video, set_idx_fn video2, set_idx_fn audio,
					     const struct es_script *script);
unsigned oracle_output_encoder_setters_mutants(void);
unsigned oracle_output_encoder_setters_mutant_probe(unsigned index, const struct es_script *script);

/* The originals against the Rust exports. */
unsigned oracle_output_encoder_setters_probe(set_fn video, set_idx_fn video2, set_idx_fn audio,
					     const struct es_script *script)
{
	const struct es_fns actual = {video, video2, audio};
	return compare(&originals, &actual, script);
}

unsigned oracle_output_encoder_setters_mutants(void)
{
	return ES_MUTANTS;
}

/* The originals against planted mutant `index`; 1 when it differs. */
unsigned oracle_output_encoder_setters_mutant_probe(unsigned index, const struct es_script *script)
{
	if (index >= ES_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(&originals, &mutants, script);
	current_shape = NULL;
	return result;
}
