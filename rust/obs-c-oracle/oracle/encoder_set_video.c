/* Tier 3 (#6153): the unchanged obs_encoder_set_video() and
 * encoder_set_video() of libobs/obs-encoder-set-video.c.h, renamed
 * oracle_obs_encoder_set_video() and oracle_encoder_set_video(), against the
 * Rust exports.
 *
 * Both run on the same real-layout encoder, through the same recording
 * stand-ins for video_output_get_info(),
 * video_output_free_frame_rate_divisor(),
 * video_output_create_with_frame_rate_divisor() and obs_encoder_get_name();
 * the exports reach them through the production adapter
 * (libobs/obs-encoder-set-video-fields.c.h, compiled here under its own
 * names, the one definition of each step in the oracle library). Every log
 * line goes through a recording log handler, with its level and formatted
 * text. Each stand-in call is logged with its arguments; after the call the
 * log gets the encoder's fields. Planted mutants of the original run through
 * the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include "encoder_fps_override.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SV_TLS __declspec(thread)
#else
#define SV_TLS _Thread_local
#endif

#define SV_LOG_MAX 32
#define SV_VIDEOS 3
#define SV_CHILDREN 4

enum sv_op {
	OP_INFO = 1,
	OP_FREE,
	OP_CREATE,
	OP_NAME,
	OP_LOG,
	OP_FIELDS,
};

/* The call as the Rust test passes it. */
struct sv_script {
	/* 0 obs_encoder_set_video(), 1 encoder_set_video(). */
	uint8_t bind;
	/* A NULL encoder. */
	uint8_t null;
	/* info.type. */
	int32_t kind;
	uint8_t active;
	uint8_t initialized;
	/* The media before the call and the video passed: 0 NULL, 1 or 2. */
	uint8_t old_media;
	uint8_t next;
	/* The encoder holds a divisor output (child 0) before the call. */
	uint8_t has_override;
	uint32_t divisor;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 10 + i video i, 20 + i
 * divisor output i, 99 anything else. A log line's text as a hash. */
struct sv_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	int64_t c;
	int64_t d;
};

struct sv_log {
	unsigned count;
	struct sv_entry entries[SV_LOG_MAX];
};

struct sv_run {
	struct sv_log *log;
	struct obs_encoder *encoder;
	struct video_output_info infos[SV_VIDEOS];
	/* Stand-in video_t objects: only their addresses are used. */
	char videos[SV_VIDEOS];
	char children[SV_CHILDREN];
	unsigned created;
};

static SV_TLS struct sv_run *current_run;

static unsigned which(const void *ptr)
{
	struct sv_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	for (unsigned i = 0; i < SV_VIDEOS; i++) {
		if (ptr == &run->videos[i])
			return 10 + i;
	}
	for (unsigned i = 0; i < SV_CHILDREN; i++) {
		if (ptr == &run->children[i])
			return 20 + i;
	}
	return 99;
}

static void record(unsigned op, const void *a, const void *b, int64_t c, int64_t d)
{
	struct sv_log *log = current_run->log;
	if (log->count < SV_LOG_MAX) {
		struct sv_entry *e = &log->entries[log->count];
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
static void sv_log_handler(int level, const char *format, va_list args, void *param)
	__attribute__((format(printf, 2, 0)));
#endif
static void sv_log_handler(int level, const char *format, va_list args, void *param)
{
	(void)param;
	char text[512];
	vsnprintf(text, sizeof(text), format, args);
	if (current_run)
		record(OP_LOG, NULL, NULL, level, text_hash(text));
}

/* The encoder's media and divisor output when a stand-in is called, so the
 * order of the reads and writes around the calls is compared too. */
static int64_t encoder_state(void)
{
	struct obs_encoder *encoder = current_run->encoder;
	return (int64_t)which(encoder->media) * 100 + which(encoder->fps_override);
}

/* The stand-ins both sides call. */
const struct video_output_info *sv_info(const video_t *video);
void sv_free(video_t *video);
video_t *sv_create(video_t *video, uint32_t divisor);
const char *sv_name(const obs_encoder_t *encoder);

const struct video_output_info *sv_info(const video_t *video)
{
	struct sv_run *run = current_run;
	record(OP_INFO, video, NULL, 0, encoder_state());
	for (unsigned i = 0; i < SV_VIDEOS; i++) {
		if ((const void *)video == &run->videos[i])
			return &run->infos[i];
	}
	return NULL;
}

void sv_free(video_t *video)
{
	record(OP_FREE, video, NULL, 0, encoder_state());
}

video_t *sv_create(video_t *video, uint32_t divisor)
{
	struct sv_run *run = current_run;
	record(OP_CREATE, video, NULL, divisor, encoder_state());
	/* As video_output_create_with_frame_rate_divisor(): none for NULL, 0
	 * or 1. */
	if (!video || divisor <= 1)
		return NULL;
	unsigned child = ++run->created;
	return child < SV_CHILDREN ? (video_t *)&run->children[child] : NULL;
}

const char *sv_name(const obs_encoder_t *encoder)
{
	record(OP_NAME, encoder, NULL, 0, 0);
	return encoder ? encoder->context.name : NULL;
}

/* The production adapter the Rust exports call, under its real names. */
#define video_output_get_info sv_info
#define video_output_free_frame_rate_divisor sv_free
#define video_output_create_with_frame_rate_divisor sv_create
#define obs_encoder_get_name sv_name
#include "libobs/obs-encoder-set-video-fields.c.h"

/* The original. */
void oracle_obs_encoder_set_video(obs_encoder_t *encoder, video_t *video);
#define obs_encoder_set_video oracle_obs_encoder_set_video
#define encoder_set_video oracle_encoder_set_video
#include "libobs/obs-encoder-set-video.c.h"
#undef encoder_set_video
#undef obs_encoder_set_video

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool active_first;
	bool no_initialized;
	bool no_free;
	bool free_keeps;
	bool swap_timebase;
	bool create_always;
	bool keep_media;
	bool create_from_old;
	bool media_before_free;
	bool no_name;
};

static SV_TLS const struct mutant_shape *current_shape;

static void mutant_bind(const struct mutant_shape *m, obs_encoder_t *encoder, video_t *video)
{
	struct obs_encoder_bind_timebase timebase;
	video_t *old = encoder->media;

	if (m->media_before_free && video)
		encoder->media = video;
	if (encoder->fps_override && !m->no_free) {
		sv_free(encoder->fps_override);
		if (!m->free_keeps)
			encoder->fps_override = NULL;
	}

	if (video) {
		const struct video_output_info *voi = sv_info(video);
		encoder->media = video;
		timebase = obs_encoder_bind_video_timebase(true, voi->fps_num, voi->fps_den);
		encoder->timebase_num = m->swap_timebase ? timebase.den : timebase.num;
		encoder->timebase_den = m->swap_timebase ? timebase.num : timebase.den;
		if (m->create_always || obs_encoder_bind_divisor_override(encoder->frame_rate_divisor))
			encoder->fps_override =
				sv_create(m->create_from_old ? old : video, encoder->frame_rate_divisor);
	} else {
		if (!m->keep_media)
			encoder->media = NULL;
		timebase = obs_encoder_bind_video_timebase(false, 0, 0);
		encoder->timebase_num = timebase.num;
		encoder->timebase_den = timebase.den;
	}
}

enum mutant_warning { WARN_NOT_VIDEO, WARN_ACTIVE, WARN_INITIALIZED };

static void mutant_warn(const struct mutant_shape *m, obs_encoder_t *encoder, enum mutant_warning warning)
{
	const char *name = m->no_name ? "" : sv_name(encoder);
	switch (warning) {
	case WARN_NOT_VIDEO:
		blog(LOG_WARNING, "obs_encoder_set_video: encoder '%s' is not a video encoder", name);
		break;
	case WARN_ACTIVE:
		blog(LOG_WARNING, "encoder '%s': Cannot apply a new video_t object while the encoder is active", name);
		break;
	case WARN_INITIALIZED:
		blog(LOG_WARNING,
		     "encoder '%s': Cannot apply a new video_t object after the encoder has been initialized", name);
		break;
	}
}

static void mutant_set(obs_encoder_t *encoder, video_t *video)
{
	const struct mutant_shape *m = current_shape;
	if (!obs_encoder_valid(encoder, "obs_encoder_set_video"))
		return;
	bool not_video = obs_encoder_audio_start_not_video((int)encoder->info.type);
	bool active = os_atomic_load_bool(&encoder->active);
	if (m->active_first && active) {
		mutant_warn(m, encoder, WARN_ACTIVE);
		return;
	}
	if (not_video) {
		mutant_warn(m, encoder, WARN_NOT_VIDEO);
		return;
	}
	if (active) {
		mutant_warn(m, encoder, WARN_ACTIVE);
		return;
	}
	if (encoder->initialized && !m->no_initialized) {
		mutant_warn(m, encoder, WARN_INITIALIZED);
		return;
	}
	mutant_bind(m, encoder, video);
}

static void mutant_bind_only(obs_encoder_t *encoder, video_t *video)
{
	mutant_bind(current_shape, encoder, video);
}

#define SV_MUTANTS 10

static const struct mutant_shape shapes[SV_MUTANTS] = {
	{.active_first = true},      {.no_initialized = true}, {.no_free = true},    {.free_keeps = true},
	{.swap_timebase = true},     {.create_always = true},  {.keep_media = true}, {.create_from_old = true},
	{.media_before_free = true}, {.no_name = true},
};

typedef void (*set_fn)(obs_encoder_t *encoder, video_t *video);

static void run(struct sv_log *log, set_fn fn, const struct sv_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct sv_run *state = calloc(1, sizeof(*state));
	if (!encoder || !state)
		abort();
	state->log = log;
	state->encoder = encoder;
	state->infos[1].fps_num = 30;
	state->infos[1].fps_den = 1;
	state->infos[2].fps_num = 60000;
	state->infos[2].fps_den = 1001;
	current_run = state;

	encoder->context.name = "video-%s";
	encoder->info.type = (enum obs_encoder_type)s->kind;
	encoder->orig_info.type = s->kind == OBS_ENCODER_VIDEO ? OBS_ENCODER_AUDIO : OBS_ENCODER_VIDEO;
	os_atomic_set_bool(&encoder->active, s->active != 0);
	encoder->initialized = s->initialized != 0;
	encoder->frame_rate_divisor = s->divisor;
	encoder->timebase_num = 7;
	encoder->timebase_den = 90000;
	unsigned old = s->old_media < SV_VIDEOS ? s->old_media : 0;
	unsigned next = s->next < SV_VIDEOS ? s->next : 0;
	encoder->media = old ? (video_t *)&state->videos[old] : NULL;
	encoder->fps_override = s->has_override ? (video_t *)&state->children[0] : NULL;

	log_handler_t saved_handler;
	void *saved_param;
	base_get_log_handler(&saved_handler, &saved_param);
	base_set_log_handler(sv_log_handler, NULL);
	oracle_encoder_fps_override_set_calls(sv_create, sv_free);
	fn(s->null ? NULL : encoder, next ? (video_t *)&state->videos[next] : NULL);
	oracle_encoder_fps_override_set_calls(NULL, NULL);
	base_set_log_handler(saved_handler, saved_param);

	record(OP_FIELDS, encoder->media, encoder->fps_override, encoder->timebase_num, encoder->timebase_den);
	record(OP_FIELDS, NULL, NULL,
	       (int64_t)encoder->info.type * 1000 + (os_atomic_load_bool(&encoder->active) ? 100 : 0) +
		       (encoder->initialized ? 10 : 0),
	       encoder->frame_rate_divisor);

	current_run = NULL;
	free(state);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sv_log *x, const struct sv_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SV_LOG_MAX ? x->count : SV_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sv_entry *a = &x->entries[i];
		const struct sv_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(set_fn expected, set_fn actual, const struct sv_script *s)
{
	struct sv_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SV_LOG_MAX || logs[1].count > SV_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_set_video_probe(set_fn set, set_fn bind, const struct sv_script *script);
unsigned oracle_encoder_set_video_mutants(void);
unsigned oracle_encoder_set_video_mutant_probe(unsigned index, const struct sv_script *script);

/* The original against `set` or `bind`, the Rust exports, as the script
 * asks. encoder_set_video() never gets a NULL encoder. */
unsigned oracle_encoder_set_video_probe(set_fn set, set_fn bind, const struct sv_script *script)
{
	if (script->bind) {
		if (script->null)
			return 0;
		return compare(oracle_encoder_set_video, bind, script);
	}
	return compare(oracle_obs_encoder_set_video, set, script);
}

unsigned oracle_encoder_set_video_mutants(void)
{
	return SV_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_set_video_mutant_probe(unsigned index, const struct sv_script *script)
{
	if (index >= SV_MUTANTS || (script->bind && script->null))
		return 0;
	current_shape = &shapes[index];
	unsigned result = script->bind ? compare(oracle_encoder_set_video, mutant_bind_only, script)
				       : compare(oracle_obs_encoder_set_video, mutant_set, script);
	current_shape = NULL;
	return result;
}
