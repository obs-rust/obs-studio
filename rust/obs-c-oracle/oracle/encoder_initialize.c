/* Tier 3 (#6285): the unchanged obs_encoder_initialize() of
 * libobs/obs-encoder-initialize.c.h, renamed oracle_*, against the Rust
 * export.
 *
 * Both run on the same real-layout encoder: with or without media (with a
 * video output info or none), active or not, already initialized or not,
 * with or without the original type's create, a create that returns NULL or
 * reroutes (to a texture-only video type, an audio type or a video type with
 * an encode), an audio, video or out-of-range original type, with or without
 * an encode callback and GPU textures, and a shutdown that gives the encoder
 * back its original video (another format) or not. The export reaches it
 * through the production adapter (libobs/obs-encoder-initialize-fields.c.h)
 * and the hybrid-only reroute flag
 * (libobs/obs-encoder-initialize-reroute.c.h), compiled here under their
 * own names, the one definition of each step in the oracle library; each
 * side's reroute reader is renamed, so the reroute oracle's stand-in keeps
 * the real name. Every call that leaves the unit is a recording stand-in
 * shared by both sides: the init mutex's lock and unlock, each log line
 * (level and text), obs_encoder_shutdown(), maybe_set_up_gpu_rescale(),
 * gpu_encode_available(), the plugin's create (with its settings, encoder,
 * whether reroute is allowed and whether info was restored), the video
 * output info read, the last error (its text) and the audio buffers' setup.
 * After the call the log gets the result, the data, initialized, the info's
 * type and both reroute flags. Planted mutants of the original run through
 * the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_init_lock.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define EI_TLS __declspec(thread)
#else
#define EI_TLS _Thread_local
#endif

#define EI_LOG_MAX 32

enum ei_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_LOG,
	OP_SHUTDOWN,
	OP_GPU_RESCALE,
	OP_GPU_AVAILABLE,
	OP_CREATE,
	OP_VIDEO_INFO,
	OP_LAST_ERROR,
	OP_INIT_AUDIO,
	OP_RESULT,
	OP_STATE,
};

/* The call as the Rust test passes it. media: 0 none, 1 a video with an
 * output info, 2 a video without one. create: 0 none, 1 returns data, 2
 * returns NULL. reroute: 0 none, 1 to a texture-only video type, 2 to an
 * audio type, 3 to a video type with an encode. orig_type: 0 audio, 1 video,
 * 2 out of range. */
struct ei_script {
	uint8_t media;
	uint8_t active;
	uint8_t initialized;
	uint8_t create;
	uint8_t reroute;
	uint8_t orig_type;
	uint8_t encode;
	uint8_t gpu;
	uint8_t shutdown_restores;
};

struct ei_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct ei_log {
	unsigned count;
	struct ei_entry entries[EI_LOG_MAX];
};

struct ei_run {
	struct ei_log *log;
	struct obs_encoder *encoder;
	const struct ei_script *script;
	bool locked;
	unsigned lock_depth;
};

static EI_TLS struct ei_run *current_run;

static char ei_plugin_data;
static char ei_settings;
static char ei_media;
static char ei_original;
/* Constant, so runs on parallel test threads share them safely. */
static const struct video_output_info ei_media_info = {.format = VIDEO_FORMAT_I420};
static const struct video_output_info ei_original_info = {.format = VIDEO_FORMAT_NV12};

static void record(unsigned op, int64_t a, int64_t b)
{
	struct ei_log *log = current_run->log;
	if (log->count < EI_LOG_MAX) {
		struct ei_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

/* FNV-1a of a string, so two texts compare by value. */
static int64_t text_hash(const char *text)
{
	if (!text)
		return -1;
	uint64_t h = 1469598103934665603ull;
	for (const char *p = text; *p; p++) {
		h ^= (unsigned char)*p;
		h *= 1099511628211ull;
	}
	return (int64_t)(h >> 1);
}

static int64_t lock_depth(void)
{
	return (int64_t)current_run->lock_depth;
}

/* 0 the media, 1 the original video, 2 NULL, 3 anything else. */
static int64_t video_id(const video_t *video)
{
	if (video == (const video_t *)&ei_media)
		return 0;
	if (video == (const video_t *)&ei_original)
		return 1;
	return video ? 3 : 2;
}

static int ei_mutex_lock(pthread_mutex_t *mutex)
{
	const char *base = (const char *)current_run->encoder;
	const char *p = (const char *)mutex;
	int64_t id = p >= base && p < base + sizeof(struct obs_encoder) ? (int64_t)(p - base) : -1;
	record(OP_LOCK, id, lock_depth());
	current_run->lock_depth++;
	return 0;
}

static int ei_mutex_unlock(pthread_mutex_t *mutex)
{
	const char *base = (const char *)current_run->encoder;
	const char *p = (const char *)mutex;
	int64_t id = p >= base && p < base + sizeof(struct obs_encoder) ? (int64_t)(p - base) : -1;
	record(OP_UNLOCK, id, lock_depth());
	if (current_run->lock_depth > 0)
		current_run->lock_depth--;
	return 0;
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void ei_blog(int level, const char *format, ...)
{
	char text[512];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	record(OP_LOG, level, text_hash(text));
}

static void ei_shutdown(obs_encoder_t *encoder)
{
	record(OP_SHUTDOWN, (encoder == current_run->encoder) | video_id(encoder->media) << 1,
	       lock_depth() | (encoder->context.data == &ei_plugin_data ? 1 : 0) << 4);
	encoder->context.data = NULL;
	if (current_run->script->shutdown_restores)
		encoder->media = (video_t *)&ei_original;
}

static void ei_gpu_rescale(struct obs_encoder *encoder)
{
	record(OP_GPU_RESCALE, (encoder == current_run->encoder) | video_id(encoder->media) << 1, lock_depth());
}

static inline bool ei_gpu_encode_available(const struct obs_encoder *encoder)
{
	record(OP_GPU_AVAILABLE, (encoder == current_run->encoder) | (int64_t)encoder->info.type << 1, lock_depth());
	return current_run->script->gpu != 0;
}

static void ei_init_audio(struct obs_encoder *encoder)
{
	record(OP_INIT_AUDIO,
	       (encoder == current_run->encoder) | (encoder->context.data == &ei_plugin_data ? 2 : 0) |
		       (int64_t)encoder->info.type << 2,
	       lock_depth());
}

static const struct video_output_info *ei_video_info(const video_t *video)
{
	record(OP_VIDEO_INFO, video_id(video), lock_depth());
	if (current_run->script->media == 2)
		return NULL;
	if (video == (const video_t *)&ei_media)
		return &ei_media_info;
	if (video == (const video_t *)&ei_original)
		return &ei_original_info;
	return NULL;
}

static void ei_set_last_error(obs_encoder_t *encoder, const char *message)
{
	record(OP_LAST_ERROR, (encoder == current_run->encoder) | (message == NULL ? 2 : 0), text_hash(message));
}

#ifdef __GNUC__
__attribute__((format(printf, 2, 3)))
#endif
static void ei_dstr_printf(struct dstr *dst, const char *format, ...)
{
	char text[512];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	size_t len = strlen(text);
	dst->array = malloc(len + 1);
	if (!dst->array)
		abort();
	memcpy(dst->array, text, len + 1);
	dst->len = len;
	dst->capacity = len + 1;
}

static void ei_dstr_free(struct dstr *dst)
{
	free(dst->array);
	dst->array = NULL;
	dst->len = 0;
	dst->capacity = 0;
}

/* Each side's reroute reader under its own name; the reroute oracle's
 * stand-in keeps the real one. */
bool ei_adapter_reroute_allowed(void);
bool ei_original_reroute_allowed(void);

static bool reroute_allowed(void)
{
	return ei_adapter_reroute_allowed() || ei_original_reroute_allowed();
}

static const char *const ei_ids[] = {"ei_original", "ei_texture", "ei_audio", "ei_video"};

static void *ei_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	const struct ei_script *s = current_run->script;
	bool restored = memcmp(&encoder->info, &encoder->orig_info, sizeof(encoder->info)) == 0;
	record(OP_CREATE,
	       (encoder == current_run->encoder) | (settings == (obs_data_t *)&ei_settings ? 2 : 0) |
		       (reroute_allowed() ? 4 : 0) | (restored ? 8 : 0),
	       lock_depth());
	if (s->reroute == 1) {
		encoder->info.type = OBS_ENCODER_VIDEO;
		encoder->info.id = ei_ids[1];
		encoder->info.encode = NULL;
	} else if (s->reroute == 2) {
		encoder->info.type = OBS_ENCODER_AUDIO;
		encoder->info.id = ei_ids[2];
		encoder->info.encode = NULL;
	} else if (s->reroute == 3) {
		encoder->info.type = OBS_ENCODER_VIDEO;
		encoder->info.id = ei_ids[3];
	}
	return s->create == 2 ? NULL : &ei_plugin_data;
}

static bool ei_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)frame;
	(void)packet;
	(void)received;
	return true;
}

/* The build maps pthread_* to oracle_* on the command line for the
 * w32-pthreads targets. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock ei_mutex_lock
#define pthread_mutex_unlock ei_mutex_unlock
#define blog ei_blog
#define obs_encoder_shutdown ei_shutdown
#define maybe_set_up_gpu_rescale ei_gpu_rescale
#define obs_encoder_set_up_gpu_rescale ei_gpu_rescale
#define gpu_encode_available ei_gpu_encode_available
#define intitialize_audio_encoder ei_init_audio
#define video_output_get_info ei_video_info
#define obs_encoder_set_last_error ei_set_last_error
#define dstr_printf ei_dstr_printf
#define dstr_free ei_dstr_free

/* The production adapter and hybrid reroute flag the Rust export calls,
 * under their real names but the reader's. */
#define can_reroute ei_adapter_can_reroute
#define obs_encoder_reroute_allowed ei_adapter_reroute_allowed
#include "libobs/obs-encoder-initialize-fields.c.h"
#include "libobs/obs-encoder-initialize-reroute.c.h"
#undef obs_encoder_reroute_allowed
#undef can_reroute

/* The original. */
bool oracle_obs_encoder_initialize(obs_encoder_t *encoder);
#define can_reroute ei_original_can_reroute
#define obs_encoder_reroute_allowed ei_original_reroute_allowed
#define obs_encoder_initialize_internal oracle_obs_encoder_initialize_internal
#define obs_encoder_initialize oracle_obs_encoder_initialize
#include "libobs/obs-encoder-initialize.c.h"
#undef obs_encoder_initialize
#undef obs_encoder_initialize_internal

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_lock;
	bool initialized_first;
	bool ignores_active;
	bool no_shutdown;
	bool no_rescale;
	bool no_reroute;
	bool keeps_reroute;
	bool no_restore;
	bool restore_after_create;
	bool audio_by_info;
	bool texture_by_orig;
	bool format_after_shutdown;
	bool refusal_keeps_data;
	bool error_before_log;
	bool refusal_initializes;
	bool no_gpu_check;
};

static EI_TLS const struct mutant_shape *current_shape;

static const char *mutant_format(obs_encoder_t *encoder)
{
	const struct video_output_info *voi = video_output_get_info(encoder->media);
	return voi ? get_video_format_name(voi->format) : "unknown";
}

static bool mutant_internal(obs_encoder_t *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (m->initialized_first && encoder->initialized)
		return true;
	if (!encoder->media) {
		blog(LOG_ERROR, "obs_encoder_initialize_internal: encoder '%s' has no media set",
		     encoder->context.name);
		return false;
	}
	if (!m->ignores_active && os_atomic_load_bool(&encoder->active))
		return true;
	if (encoder->initialized)
		return true;

	if (!m->no_shutdown)
		obs_encoder_shutdown(encoder);
	if (!m->no_rescale)
		maybe_set_up_gpu_rescale(encoder);

	if (encoder->orig_info.create) {
		if (!m->no_reroute)
			ei_original_can_reroute = true;
		if (!m->no_restore && !m->restore_after_create)
			encoder->info = encoder->orig_info;
		encoder->context.data = encoder->orig_info.create(encoder->context.settings, encoder);
		if (m->restore_after_create)
			encoder->info = encoder->orig_info;
		if (!m->keeps_reroute)
			ei_original_can_reroute = false;
	}
	if (!encoder->context.data)
		return false;

	const struct obs_encoder_info *texture_info = m->texture_by_orig ? &encoder->orig_info : &encoder->info;
	if (texture_info->type == OBS_ENCODER_VIDEO && !texture_info->encode &&
	    (m->no_gpu_check || !gpu_encode_available(encoder))) {
		const char *format = m->format_after_shutdown ? NULL : mutant_format(encoder);
		if (!m->error_before_log)
			blog(LOG_ERROR,
			     "Encoder '%s' (%s) can only encode GPU textures, which are not "
			     "available for video format %s",
			     encoder->context.name, encoder->info.id, format ? format : mutant_format(encoder));
		if (!m->refusal_keeps_data)
			obs_encoder_shutdown(encoder);
		if (!format)
			format = mutant_format(encoder);
		struct dstr msg = {0};
		dstr_printf(&msg,
			    "The selected encoder can only encode GPU textures, which are not available "
			    "for the %s color format. Use the NV12 or P010 color format, or a different encoder.",
			    format);
		obs_encoder_set_last_error(encoder, msg.array);
		dstr_free(&msg);
		if (m->error_before_log)
			blog(LOG_ERROR,
			     "Encoder '%s' (%s) can only encode GPU textures, which are not "
			     "available for video format %s",
			     encoder->context.name, encoder->info.id, format);
		if (m->refusal_initializes)
			encoder->initialized = true;
		return false;
	}

	if ((m->audio_by_info ? encoder->info.type : encoder->orig_info.type) == OBS_ENCODER_AUDIO)
		intitialize_audio_encoder(encoder);

	encoder->initialized = true;
	return true;
}

static bool mutant_initialize(obs_encoder_t *encoder)
{
	bool success;
	if (!encoder)
		return false;
	if (!current_shape->no_lock)
		pthread_mutex_lock(&encoder->init_mutex);
	success = mutant_internal(encoder);
	if (!current_shape->no_lock)
		pthread_mutex_unlock(&encoder->init_mutex);
	return success;
}

#undef obs_encoder_reroute_allowed
#undef can_reroute
#undef dstr_free
#undef dstr_printf
#undef obs_encoder_set_last_error
#undef video_output_get_info
#undef intitialize_audio_encoder
#undef gpu_encode_available
#undef obs_encoder_set_up_gpu_rescale
#undef maybe_set_up_gpu_rescale
#undef obs_encoder_shutdown
#undef blog
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

#define EI_MUTANTS 16

static const struct mutant_shape shapes[EI_MUTANTS] = {
	{.no_lock = true},
	{.initialized_first = true},
	{.ignores_active = true},
	{.no_shutdown = true},
	{.no_rescale = true},
	{.no_reroute = true},
	{.keeps_reroute = true},
	{.no_restore = true},
	{.restore_after_create = true},
	{.audio_by_info = true},
	{.texture_by_orig = true},
	{.format_after_shutdown = true},
	{.refusal_keeps_data = true},
	{.error_before_log = true},
	{.refusal_initializes = true},
	{.no_gpu_check = true},
};

typedef bool (*initialize_fn)(obs_encoder_t *encoder);

/* The Rust guard of init_mutex locks through the same recorder. */
static const struct oracle_encoder_init_lock_hooks init_hooks = {ei_mutex_lock, ei_mutex_unlock, NULL};

static void run(struct ei_log *log, initialize_fn fn, const struct ei_script *s)
{
	struct ei_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->encoder = calloc(1, sizeof(struct obs_encoder));
	if (!state->encoder)
		abort();
	state->log = log;
	state->script = s;
	current_run = state;
	ei_adapter_can_reroute = false;
	ei_original_can_reroute = false;

	struct obs_encoder *encoder = state->encoder;
	encoder->context.name = (char *)"ei encoder";
	encoder->context.settings = (obs_data_t *)&ei_settings;
	encoder->media = s->media ? (video_t *)&ei_media : NULL;
	encoder->original_video = (video_t *)&ei_original;
	encoder->active = s->active != 0;
	encoder->initialized = s->initialized != 0;
	encoder->orig_info.id = ei_ids[0];
	encoder->orig_info.type = s->orig_type == 0   ? OBS_ENCODER_AUDIO
				  : s->orig_type == 1 ? OBS_ENCODER_VIDEO
						      : (enum obs_encoder_type)5;
	encoder->orig_info.encode = s->encode ? ei_encode : NULL;
	encoder->orig_info.create = s->create ? ei_create : NULL;
	/* The active info starts as something else, so a missing restore
	 * shows. */
	encoder->info.id = ei_ids[3];
	encoder->info.type = OBS_ENCODER_VIDEO;
	encoder->info.encode = NULL;

	oracle_encoder_init_lock_set(&init_hooks);
	bool result = fn(encoder);
	oracle_encoder_init_lock_set(NULL);

	record(OP_RESULT, result,
	       (encoder->context.data == &ei_plugin_data ? 1 : 0) | (encoder->initialized ? 2 : 0) |
		       (ei_adapter_can_reroute ? 4 : 0) | (ei_original_can_reroute ? 8 : 0));
	record(OP_STATE, (int64_t)encoder->info.type | video_id(encoder->media) << 4,
	       text_hash(encoder->info.id) ^ (encoder->info.encode ? 1 : 0) ^ lock_depth() << 2);

	current_run = NULL;
	ei_adapter_can_reroute = false;
	ei_original_can_reroute = false;
	free(state->encoder);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ei_log *x, const struct ei_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < EI_LOG_MAX ? x->count : EI_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ei_entry *a = &x->entries[i];
		const struct ei_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(initialize_fn expected, initialize_fn actual, const struct ei_script *s)
{
	struct ei_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > EI_LOG_MAX || logs[1].count > EI_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_initialize_probe(initialize_fn actual, const struct ei_script *script);
unsigned oracle_encoder_initialize_null_probe(initialize_fn actual);
unsigned oracle_encoder_initialize_mutants(void);
unsigned oracle_encoder_initialize_mutant_probe(unsigned index, const struct ei_script *script);
size_t oracle_encoder_initialize_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_encoder_initialize_script_size(void)
{
	return sizeof(struct ei_script);
}

/* The original against the Rust export `actual`. */
unsigned oracle_encoder_initialize_probe(initialize_fn actual, const struct ei_script *script)
{
	return compare(oracle_obs_encoder_initialize, actual, script);
}

/* A NULL encoder: both refuse it without a call (no run is current, so any
 * stand-in would crash). 0 when both return false. */
unsigned oracle_encoder_initialize_null_probe(initialize_fn actual)
{
	return (oracle_obs_encoder_initialize(NULL) ? 1 : 0) | (actual(NULL) ? 2 : 0);
}

unsigned oracle_encoder_initialize_mutants(void)
{
	return EI_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_initialize_mutant_probe(unsigned index, const struct ei_script *script)
{
	if (index >= EI_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_initialize, mutant_initialize, script);
	current_shape = NULL;
	return result;
}
