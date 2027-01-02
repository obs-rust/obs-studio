/* Tier 3 (#6166): the unchanged obs_encoder_unbind_video() and
 * obs_encoder_rebind_video() of libobs/obs-encoder-unbind-video.c.h, renamed
 * oracle_obs_encoder_unbind_video() and oracle_obs_encoder_rebind_video(),
 * against the Rust exports.
 *
 * Both run on the same real-layout encoder, through the same recording
 * stand-ins for the init lock, obs_encoder_shutdown() and
 * encoder_set_video(); the exports reach them through the production
 * adapter (libobs/obs-encoder-unbind-video-fields.c.h, compiled here under
 * its own names, the one definition of each step in the oracle library).
 * Each stand-in call is logged with its arguments and the encoder's media,
 * original video and initialized flag at that moment; after the call the
 * log gets the encoder's fields and the result. Planted mutants of the
 * original run through the same probe. No intentional differences. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_init_lock.h"
#include <stdlib.h>

#if defined(_MSC_VER)
#define UV_TLS __declspec(thread)
#else
#define UV_TLS _Thread_local
#endif

#define UV_LOG_MAX 32
#define UV_VIDEOS 5
#define UV_LIST_MAX 3

enum uv_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_SHUTDOWN,
	OP_SET,
	OP_FIELDS,
	OP_RESULT,
};

/* The call as the Rust test passes it. */
struct uv_script {
	/* 0 obs_encoder_unbind_video(), 1 obs_encoder_rebind_video(). */
	uint8_t rebind;
	/* info.type. */
	int32_t kind;
	uint8_t active;
	uint8_t initialized;
	/* The media and original video before the call: 0 NULL, else video i. */
	uint8_t media;
	uint8_t original;
	/* The videos passed to unbind, as a list shape (see list_of()). */
	uint8_t list;
	/* The video passed to rebind: 0 NULL, else video i. */
	uint8_t next;
	/* The shutdown puts this video back as the media (a GPU rescaled
	 * encoder's main video): 0 none, else video i. */
	uint8_t restores;
};

/* Each pointer as an index: 0 NULL, 1 the encoder, 2 its init mutex, 10 + i
 * video i, 99 anything else. */
struct uv_entry {
	unsigned op;
	unsigned a;
	unsigned b;
	int64_t c;
	int64_t d;
};

struct uv_log {
	unsigned count;
	struct uv_entry entries[UV_LOG_MAX];
};

struct uv_run {
	struct uv_log *log;
	struct obs_encoder *encoder;
	/* Stand-in video_t objects: only their addresses are used. */
	char videos[UV_VIDEOS];
	unsigned restores;
};

static UV_TLS struct uv_run *current_run;

static unsigned which(const void *ptr)
{
	struct uv_run *run = current_run;
	if (!ptr)
		return 0;
	if (ptr == run->encoder)
		return 1;
	if (ptr == &run->encoder->init_mutex)
		return 2;
	for (unsigned i = 0; i < UV_VIDEOS; i++) {
		if (ptr == &run->videos[i])
			return 10 + i;
	}
	return 99;
}

static video_t *video_at(unsigned index)
{
	return index && index < UV_VIDEOS ? (video_t *)&current_run->videos[index] : NULL;
}

static int64_t encoder_state(void)
{
	struct obs_encoder *encoder = current_run->encoder;
	return (int64_t)which(encoder->media) * 1000 + (int64_t)which(encoder->original_video) * 10 +
	       (encoder->initialized ? 1 : 0);
}

static void record(unsigned op, const void *a, const void *b, int64_t c)
{
	struct uv_log *log = current_run->log;
	if (log->count < UV_LOG_MAX) {
		struct uv_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = which(a);
		e->b = which(b);
		e->c = c;
		e->d = encoder_state();
	}
	log->count++;
}

/* The stand-ins both sides call. */
int uv_lock(pthread_mutex_t *mutex);
int uv_unlock(pthread_mutex_t *mutex);
void uv_shutdown(obs_encoder_t *encoder);
void uv_set(obs_encoder_t *encoder, video_t *video);

int uv_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex, NULL, 0);
	return 0;
}

int uv_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex, NULL, 0);
	return 0;
}

/* As obs_encoder_shutdown() of a GPU rescaled encoder: its main video comes
 * back as the media. */
void uv_shutdown(obs_encoder_t *encoder)
{
	record(OP_SHUTDOWN, encoder, NULL, 0);
	if (current_run->restores)
		encoder->media = video_at(current_run->restores);
}

/* As encoder_set_video(): the media. */
void uv_set(obs_encoder_t *encoder, video_t *video)
{
	record(OP_SET, encoder, video, 0);
	encoder->media = video;
}

/* The production adapter the Rust exports call, under its real names. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock uv_lock
#define pthread_mutex_unlock uv_unlock
#define obs_encoder_shutdown uv_shutdown
#define encoder_set_video uv_set
#include "libobs/obs-encoder-unbind-video-fields.c.h"

/* The original. */
#define obs_encoder_unbind_video oracle_obs_encoder_unbind_video
#define obs_encoder_rebind_video oracle_obs_encoder_rebind_video
video_t *oracle_obs_encoder_unbind_video(obs_encoder_t *encoder, video_t *const *videos, size_t num);
void oracle_obs_encoder_rebind_video(obs_encoder_t *encoder, video_t *video);
#include "libobs/obs-encoder-unbind-video.c.h"
#undef obs_encoder_rebind_video
#undef obs_encoder_unbind_video

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_type_check;
	bool first_only;
	bool ignore_active;
	bool no_shutdown;
	bool keep_initialized;
	bool media_before_shutdown;
	bool no_clear_original;
	bool set_outside_lock;
	bool rebind_ignores_initialized;
	bool rebind_ignores_active;
	bool rebind_ignores_media;
};

static UV_TLS const struct mutant_shape *current_shape;

static video_t *mutant_unbind(obs_encoder_t *encoder, video_t *const *videos, size_t num)
{
	const struct mutant_shape *m = current_shape;
	video_t *video = NULL;
	bool bound = false;

	if (!m->no_type_check && obs_encoder_audio_start_not_video((int)encoder->info.type))
		return NULL;

	uv_lock(&encoder->init_mutex);
	size_t limit = m->first_only && num > 1 ? 1 : num;
	for (size_t i = 0; encoder->media && i < limit && !bound; i++)
		bound = encoder->media == videos[i];

	if (bound && (m->ignore_active || !os_atomic_load_bool(&encoder->active))) {
		video_t *before = encoder->media;
		if (encoder->initialized && !m->no_shutdown) {
			uv_shutdown(encoder);
			if (!m->keep_initialized)
				encoder->initialized = false;
		}
		video = m->media_before_shutdown ? before : encoder->media;
		if (m->set_outside_lock) {
			if (!m->no_clear_original)
				encoder->original_video = NULL;
			uv_unlock(&encoder->init_mutex);
			uv_set(encoder, NULL);
			return video;
		}
		uv_set(encoder, NULL);
		if (!m->no_clear_original)
			encoder->original_video = NULL;
	}
	uv_unlock(&encoder->init_mutex);
	return video;
}

static void mutant_rebind(obs_encoder_t *encoder, video_t *video)
{
	const struct mutant_shape *m = current_shape;
	uv_lock(&encoder->init_mutex);
	if ((m->rebind_ignores_media || !encoder->media) && (m->rebind_ignores_initialized || !encoder->initialized) &&
	    (m->rebind_ignores_active || !os_atomic_load_bool(&encoder->active)))
		uv_set(encoder, video);
	uv_unlock(&encoder->init_mutex);
}

#define UV_MUTANTS 11

static const struct mutant_shape shapes[UV_MUTANTS] = {
	{.no_type_check = true},         {.first_only = true},           {.ignore_active = true},
	{.no_shutdown = true},           {.keep_initialized = true},     {.media_before_shutdown = true},
	{.no_clear_original = true},     {.set_outside_lock = true},     {.rebind_ignores_initialized = true},
	{.rebind_ignores_active = true}, {.rebind_ignores_media = true},
};

typedef video_t *(*unbind_fn)(obs_encoder_t *encoder, video_t *const *videos, size_t num);
typedef void (*rebind_fn)(obs_encoder_t *encoder, video_t *video);

/* The list shapes: 0 empty, 1 {1}, 2 {2}, 3 {1, 2}, 4 {2, 1}, 5 {NULL, 1},
 * 6 {3, 4, 1}. */
static size_t list_of(uint8_t list, video_t **out)
{
	static const unsigned shapes_of[7][UV_LIST_MAX + 1] = {
		{0}, {1, 1}, {1, 2}, {2, 1, 2}, {2, 2, 1}, {2, 0, 1}, {3, 3, 4, 1},
	};
	const unsigned *shape = shapes_of[list < 7 ? list : 0];
	for (unsigned i = 0; i < shape[0]; i++)
		out[i] = video_at(shape[1 + i]);
	return shape[0];
}

/* The Rust guard of init_mutex locks through the same recorder. */
static const struct oracle_encoder_init_lock_hooks init_hooks = {uv_lock, uv_unlock, NULL};

static void run(struct uv_log *log, unbind_fn unbind, rebind_fn rebind, const struct uv_script *s)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	struct uv_run *state = calloc(1, sizeof(*state));
	if (!encoder || !state)
		abort();
	state->log = log;
	state->encoder = encoder;
	state->restores = s->restores < UV_VIDEOS ? s->restores : 0;
	current_run = state;
	oracle_encoder_init_lock_set(&init_hooks);

	encoder->info.type = (enum obs_encoder_type)s->kind;
	encoder->orig_info.type = s->kind == OBS_ENCODER_VIDEO ? OBS_ENCODER_AUDIO : OBS_ENCODER_VIDEO;
	os_atomic_set_bool(&encoder->active, s->active != 0);
	encoder->initialized = s->initialized != 0;
	encoder->media = video_at(s->media);
	encoder->original_video = video_at(s->original);
	encoder->timebase_num = 7;
	encoder->timebase_den = 90000;

	video_t *result = NULL;
	if (s->rebind) {
		rebind(encoder, video_at(s->next));
	} else {
		video_t *list[UV_LIST_MAX] = {0};
		size_t num = list_of(s->list, list);
		result = unbind(encoder, num ? list : NULL, num);
	}

	record(OP_RESULT, result, NULL, 0);
	record(OP_FIELDS, encoder->media, encoder->original_video,
	       (int64_t)encoder->info.type * 1000 + (os_atomic_load_bool(&encoder->active) ? 100 : 0) +
		       (encoder->initialized ? 10 : 0) + (int64_t)encoder->timebase_num);

	current_run = NULL;
	oracle_encoder_init_lock_set(NULL);
	free(state);
	free(encoder);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct uv_log *x, const struct uv_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < UV_LOG_MAX ? x->count : UV_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct uv_entry *a = &x->entries[i];
		const struct uv_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b || a->c != b->c || a->d != b->d)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(unbind_fn eu, rebind_fn er, unbind_fn au, rebind_fn ar, const struct uv_script *s)
{
	struct uv_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], eu, er, s);
	run(&logs[1], au, ar, s);
	unsigned result = 0;
	if (logs[0].count > UV_LOG_MAX || logs[1].count > UV_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_unbind_video_probe(unbind_fn unbind, rebind_fn rebind, const struct uv_script *script);
unsigned oracle_encoder_unbind_video_mutants(void);
unsigned oracle_encoder_unbind_video_mutant_probe(unsigned index, const struct uv_script *script);

/* The original against `unbind` and `rebind`, the Rust exports. */
unsigned oracle_encoder_unbind_video_probe(unbind_fn unbind, rebind_fn rebind, const struct uv_script *script)
{
	return compare(oracle_obs_encoder_unbind_video, oracle_obs_encoder_rebind_video, unbind, rebind, script);
}

unsigned oracle_encoder_unbind_video_mutants(void)
{
	return UV_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_unbind_video_mutant_probe(unsigned index, const struct uv_script *script)
{
	if (index >= UV_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_unbind_video, oracle_obs_encoder_rebind_video, mutant_unbind,
				  mutant_rebind, script);
	current_shape = NULL;
	return result;
}

#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")
