/* Tier 3 (#6274): the unchanged obs_encoder_shutdown() of
 * libobs/obs-encoder-shutdown.c.h, renamed oracle_*, against the Rust
 * export.
 *
 * Both run on the same real-layout encoder and fixture core: with or
 * without plugin data, a last error and set timing state, zero to three
 * paired encoders (a release that shrinks the list or not: the C re-reads
 * its length each time), and zero to three core mixes, each with its video
 * (another one, the encoder's media or its original video), encoder-only or
 * not, and one or two encoder references. The export reaches it through the
 * production adapter (libobs/obs-encoder-shutdown-fields.c.h, compiled here
 * under its own names, the one definition of each step in the oracle
 * library). The GPU rescale decisions are the oracle's C originals. Every
 * other call that leaves the unit is a recording stand-in shared by both
 * sides: the init and mixes mutexes' lock and unlock, the plugin's destroy
 * (with its data, the timing, paired, error and mix state at that moment),
 * encoder_set_video() (which also sets the media, as the real one does),
 * obs_free_video_mix() (with the list's length and the lock state), each
 * paired encoder's weak release, the paired list's free and the last error
 * change. After the call the log gets the data, the timing fields, the
 * media, the mixes left with their references, the paired list and the
 * lock state. Planted mutants of the original run through the same probe.
 * Nothing is really freed: the stand-ins only record, and the probe frees
 * its own allocations. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define SD_TLS __declspec(thread)
#else
#define SD_TLS _Thread_local
#endif

#define SD_LOG_MAX 64
#define SD_MIXES_MAX 3
#define SD_PAIRED_MAX 3

enum sd_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_PLUGIN_DESTROY,
	OP_SET_VIDEO,
	OP_FREE_MIX,
	OP_WEAK_RELEASE,
	OP_DARRAY_FREE,
	OP_LAST_ERROR,
	OP_STATE,
	OP_STATE_MIX,
};

/* The call as the Rust test passes it. A mix kind: bits 0-1 its video (0
 * another one, 1 the encoder's media, 2 its original video), bit 2
 * encoder-only, bit 3 two references instead of one. */
struct sd_script {
	uint8_t data;
	uint8_t error;
	uint8_t timing;
	uint8_t paired;
	uint8_t shrink;
	uint8_t mixes;
	uint8_t mix[SD_MIXES_MAX];
};

struct sd_entry {
	unsigned op;
	int64_t a;
	int64_t b;
};

struct sd_log {
	unsigned count;
	struct sd_entry entries[SD_LOG_MAX];
};

struct sd_run {
	struct sd_log *log;
	struct obs_encoder *encoder;
	struct obs_core_video_mix *mixes[SD_MIXES_MAX];
	struct obs_weak_encoder *paired[SD_PAIRED_MAX];
	bool shrink;
	bool init_locked;
	bool mixes_locked;
	bool error;
};

static SD_TLS struct sd_run *current_run;
static SD_TLS struct obs_core sd_core;

static char sd_plugin_data;
static char sd_media;
static char sd_original;
static char sd_other;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct sd_log *log = current_run->log;
	if (log->count < SD_LOG_MAX) {
		struct sd_entry *e = &log->entries[log->count];
		e->op = op;
		e->a = a;
		e->b = b;
	}
	log->count++;
}

static struct obs_core *sd_read_core(void)
{
	return &sd_core;
}

/* Which mutex: the encoder field's offset, -2 the core's mixes mutex, -1
 * anything else. */
static int64_t mutex_id(const pthread_mutex_t *mutex)
{
	if (mutex == &sd_core.video.mixes_mutex)
		return -2;
	const char *base = (const char *)current_run->encoder;
	const char *p = (const char *)mutex;
	if (p >= base && p < base + sizeof(struct obs_encoder))
		return (int64_t)(p - base);
	return -1;
}

/* 0 another video, 1 the media stand-in, 2 the original, 3 NULL. */
static int64_t video_id(const video_t *video)
{
	if (!video)
		return 3;
	if (video == (const video_t *)&sd_media)
		return 1;
	if (video == (const video_t *)&sd_original)
		return 2;
	return 0;
}

static int64_t mix_index(const struct obs_core_video_mix *mix)
{
	for (size_t i = 0; i < SD_MIXES_MAX; i++)
		if (current_run->mixes[i] == mix)
			return (int64_t)i;
	return -1;
}

static int64_t paired_index(const struct obs_weak_encoder *weak)
{
	for (size_t i = 0; i < SD_PAIRED_MAX; i++)
		if (current_run->paired[i] == weak)
			return (int64_t)i;
	return -1;
}

/* Bit 0: init locked, bit 1: mixes locked, bit 2: last error set. */
static int64_t lock_bits(void)
{
	return (current_run->init_locked ? 1 : 0) | (current_run->mixes_locked ? 2 : 0) | (current_run->error ? 4 : 0);
}

/* The timing fields as bits: each one still set. */
static int64_t timing_bits(const struct obs_encoder *e)
{
	return (e->first_received ? 1 : 0) | (e->offset_usec ? 2 : 0) | (e->start_ts_set ? 4 : 0) |
	       (e->start_ts ? 8 : 0) | (e->frame_rate_divisor_counter ? 16 : 0) | (e->gpu_encode_failed ? 32 : 0);
}

static int sd_mutex_lock(pthread_mutex_t *mutex)
{
	int64_t id = mutex_id(mutex);
	record(OP_LOCK, id, lock_bits());
	if (id == -2)
		current_run->mixes_locked = true;
	else
		current_run->init_locked = true;
	return 0;
}

static int sd_mutex_unlock(pthread_mutex_t *mutex)
{
	int64_t id = mutex_id(mutex);
	record(OP_UNLOCK, id, lock_bits());
	if (id == -2)
		current_run->mixes_locked = false;
	else
		current_run->init_locked = false;
	return 0;
}

static void sd_plugin_destroy(void *data)
{
	const struct obs_encoder *e = current_run->encoder;
	record(OP_PLUGIN_DESTROY,
	       (data == &sd_plugin_data ? 1 : 0) | (data == NULL ? 2 : 0) | timing_bits(e) << 2 |
		       (int64_t)e->paired_encoders.num << 8 | video_id(e->media) << 12,
	       lock_bits() | (int64_t)sd_core.video.mixes.num << 4);
}

static void sd_set_video(obs_encoder_t *encoder, video_t *video)
{
	record(OP_SET_VIDEO, (encoder == current_run->encoder) | video_id(video) << 1,
	       lock_bits() | video_id(encoder->media) << 4);
	encoder->media = video;
}

static void sd_free_mix(struct obs_core_video_mix *mix)
{
	record(OP_FREE_MIX, mix_index(mix), lock_bits() | (int64_t)sd_core.video.mixes.num << 4);
}

static void sd_weak_release(obs_weak_encoder_t *weak)
{
	struct obs_encoder *e = current_run->encoder;
	record(OP_WEAK_RELEASE, paired_index(weak), lock_bits() | (int64_t)e->paired_encoders.num << 4);
	if (current_run->shrink && e->paired_encoders.num > 0)
		e->paired_encoders.num--;
}

static void sd_darray_free(struct darray *da)
{
	const char *base = (const char *)current_run->encoder;
	const char *p = (const char *)da;
	int64_t offset = p >= base && p < base + sizeof(struct obs_encoder) ? (int64_t)(p - base) : -1;
	record(OP_DARRAY_FREE, offset, lock_bits());
	da->array = NULL;
	da->num = 0;
	da->capacity = 0;
}

static void sd_set_last_error(obs_encoder_t *encoder, const char *message)
{
	record(OP_LAST_ERROR, (encoder == current_run->encoder) | (message == NULL ? 2 : 0), lock_bits());
	current_run->error = message != NULL;
}

enum obs_encoder_gpu_rescale_release oracle_obs_encoder_gpu_rescale_release_step(bool is_media, bool encoder_only);
long oracle_obs_encoder_gpu_rescale_release_refs(long encoder_refs, bool *last);

/* The build maps pthread_* to oracle_* on the command line for the
 * w32-pthreads targets. */
#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock sd_mutex_lock
#define pthread_mutex_unlock sd_mutex_unlock
#define obs (sd_read_core())
#define encoder_set_video sd_set_video
#define obs_free_video_mix sd_free_mix
#define obs_weak_encoder_release sd_weak_release
#define darray_free sd_darray_free
#define obs_encoder_set_last_error sd_set_last_error
#define obs_encoder_gpu_rescale_release_step oracle_obs_encoder_gpu_rescale_release_step
#define obs_encoder_gpu_rescale_release_refs oracle_obs_encoder_gpu_rescale_release_refs

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-shutdown-fields.c.h"

/* The original. */
void oracle_obs_encoder_shutdown(obs_encoder_t *encoder);
#define obs_encoder_shutdown oracle_obs_encoder_shutdown
#include "libobs/obs-encoder-shutdown.c.h"
#undef obs_encoder_shutdown

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_init_lock;
	bool destroy_without_data;
	bool keeps_data;
	bool timing_before_destroy;
	bool keeps_offset;
	bool mix_before_destroy;
	bool stop_continues;
	bool skip_stops;
	bool no_restore;
	bool erase_always;
	bool mix_count_once;
	bool erase_rewalks;
	bool no_mixes_lock;
	bool paired_skips_last;
	bool keeps_paired;
	bool error_only_with_data;
	bool unlock_before_error;
};

static SD_TLS const struct mutant_shape *current_shape;

static void mutant_clear_mix(obs_encoder_t *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (!m->no_mixes_lock)
		pthread_mutex_lock(&obs->video.mixes_mutex);
	size_t count = obs->video.mixes.num;
	for (size_t i = 0; i < (m->mix_count_once ? count : obs->video.mixes.num); i++) {
		if (i >= obs->video.mixes.num) {
			/* A stale length reads past the list: recorded, not run
			 * (da_erase() would assert). */
			record(OP_FREE_MIX, -9, 0);
			break;
		}
		struct obs_core_video_mix *mix = obs->video.mixes.array[i];
		enum obs_encoder_gpu_rescale_release step =
			obs_encoder_gpu_rescale_release_step(mix->video == encoder->media, mix->encoder_only_mix);
		if (m->stop_continues && step == OBS_ENCODER_GPU_RESCALE_RELEASE_STOP)
			continue;
		if (m->skip_stops && step == OBS_ENCODER_GPU_RESCALE_RELEASE_SKIP)
			break;
		if (step == OBS_ENCODER_GPU_RESCALE_RELEASE_SKIP)
			continue;
		if (step == OBS_ENCODER_GPU_RESCALE_RELEASE_STOP)
			break;

		bool last;
		if (!m->no_restore)
			encoder_set_video(encoder, encoder->original_video);
		mix->encoder_refs = obs_encoder_gpu_rescale_release_refs(mix->encoder_refs, &last);
		if (last || m->erase_always) {
			da_erase(obs->video.mixes, i);
			obs_free_video_mix(mix);
			if (m->erase_rewalks)
				i--;
		}
	}
	if (!m->no_mixes_lock)
		pthread_mutex_unlock(&obs->video.mixes_mutex);
}

static void mutant_reset(obs_encoder_t *encoder)
{
	os_atomic_set_bool(&encoder->first_received, false);
	if (!current_shape->keeps_offset)
		encoder->offset_usec = 0;
	os_atomic_set_bool(&encoder->start_ts_set, false);
	encoder->start_ts = 0;
	encoder->frame_rate_divisor_counter = 0;
	os_atomic_set_bool(&encoder->gpu_encode_failed, false);
}

static void mutant_shutdown(obs_encoder_t *encoder)
{
	const struct mutant_shape *m = current_shape;
	if (!m->no_init_lock)
		pthread_mutex_lock(&encoder->init_mutex);
	if (encoder->context.data || m->destroy_without_data) {
		if (m->timing_before_destroy)
			mutant_reset(encoder);
		if (m->mix_before_destroy)
			mutant_clear_mix(encoder);
		encoder->info.destroy(encoder->context.data);
		if (!m->keeps_data)
			encoder->context.data = NULL;
		if (!m->timing_before_destroy)
			mutant_reset(encoder);
		if (!m->mix_before_destroy)
			mutant_clear_mix(encoder);

		size_t paired = encoder->paired_encoders.num;
		if (m->paired_skips_last && paired > 0)
			paired--;
		for (size_t i = 0; i < (m->paired_skips_last ? paired : encoder->paired_encoders.num); i++)
			obs_weak_encoder_release(encoder->paired_encoders.array[i]);
		if (!m->keeps_paired)
			da_free(encoder->paired_encoders);
		if (m->error_only_with_data)
			obs_encoder_set_last_error(encoder, NULL);
	}
	if (m->unlock_before_error && !m->no_init_lock)
		pthread_mutex_unlock(&encoder->init_mutex);
	if (!m->error_only_with_data)
		obs_encoder_set_last_error(encoder, NULL);
	if (!m->unlock_before_error && !m->no_init_lock)
		pthread_mutex_unlock(&encoder->init_mutex);
}

#undef obs_encoder_gpu_rescale_release_refs
#undef obs_encoder_gpu_rescale_release_step
#undef obs_encoder_set_last_error
#undef darray_free
#undef obs_weak_encoder_release
#undef obs_free_video_mix
#undef encoder_set_video
#undef obs
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

#define SD_MUTANTS 17

static const struct mutant_shape shapes[SD_MUTANTS] = {
	{.no_init_lock = true},          {.destroy_without_data = true}, {.keeps_data = true},
	{.timing_before_destroy = true}, {.keeps_offset = true},         {.mix_before_destroy = true},
	{.stop_continues = true},        {.skip_stops = true},           {.no_restore = true},
	{.erase_always = true},          {.mix_count_once = true},       {.erase_rewalks = true},
	{.no_mixes_lock = true},         {.paired_skips_last = true},    {.keeps_paired = true},
	{.error_only_with_data = true},  {.unlock_before_error = true},
};

typedef void (*shutdown_fn)(obs_encoder_t *encoder);

static void run(struct sd_log *log, shutdown_fn fn, const struct sd_script *s)
{
	struct sd_run *state = calloc(1, sizeof(*state));
	if (!state)
		abort();
	state->encoder = calloc(1, sizeof(struct obs_encoder));
	if (!state->encoder)
		abort();
	for (size_t i = 0; i < SD_MIXES_MAX; i++) {
		state->mixes[i] = calloc(1, sizeof(struct obs_core_video_mix));
		if (!state->mixes[i])
			abort();
	}
	for (size_t i = 0; i < SD_PAIRED_MAX; i++) {
		state->paired[i] = calloc(1, sizeof(struct obs_weak_encoder));
		if (!state->paired[i])
			abort();
	}
	state->log = log;
	state->shrink = s->shrink != 0;
	state->error = s->error != 0;
	current_run = state;

	memset(&sd_core, 0, sizeof(sd_core));
	size_t mixes = s->mixes < SD_MIXES_MAX ? s->mixes : SD_MIXES_MAX;
	/* Room for every mix, so a mutant that reads past the length reads a
	 * stale entry, not past the allocation. */
	struct obs_core_video_mix **mix_array = calloc(SD_MIXES_MAX, sizeof(*mix_array));
	if (!mix_array)
		abort();
	for (size_t i = 0; i < mixes; i++) {
		struct obs_core_video_mix *mix = state->mixes[i];
		uint8_t kind = s->mix[i];
		unsigned video = kind & 3;
		mix->video = video == 1   ? (video_t *)&sd_media
			     : video == 2 ? (video_t *)&sd_original
					  : (video_t *)&sd_other;
		mix->encoder_only_mix = (kind & 4) != 0;
		mix->encoder_refs = (kind & 8) ? 2 : 1;
		mix_array[i] = mix;
	}
	sd_core.video.mixes.array = mix_array;
	sd_core.video.mixes.num = mixes;
	sd_core.video.mixes.capacity = SD_MIXES_MAX;

	struct obs_encoder *encoder = state->encoder;
	encoder->info.destroy = sd_plugin_destroy;
	encoder->context.data = s->data ? &sd_plugin_data : NULL;
	encoder->media = (video_t *)&sd_media;
	encoder->original_video = (video_t *)&sd_original;
	if (s->timing) {
		encoder->first_received = true;
		encoder->offset_usec = 5;
		encoder->start_ts_set = true;
		encoder->start_ts = 7;
		encoder->frame_rate_divisor_counter = 3;
		encoder->gpu_encode_failed = true;
	}
	size_t paired = s->paired < SD_PAIRED_MAX ? s->paired : SD_PAIRED_MAX;
	struct obs_weak_encoder **paired_array = calloc(SD_PAIRED_MAX, sizeof(*paired_array));
	if (!paired_array)
		abort();
	for (size_t i = 0; i < SD_PAIRED_MAX; i++)
		paired_array[i] = state->paired[i];
	encoder->paired_encoders.array = paired_array;
	encoder->paired_encoders.num = paired;
	encoder->paired_encoders.capacity = SD_PAIRED_MAX;

	fn(encoder);

	record(OP_STATE,
	       (encoder->context.data == &sd_plugin_data ? 1 : 0) | timing_bits(encoder) << 1 |
		       video_id(encoder->media) << 8,
	       lock_bits() | (int64_t)encoder->paired_encoders.num << 4 |
		       (encoder->paired_encoders.array ? 1 : 0) << 8 | (int64_t)sd_core.video.mixes.num << 12);
	for (size_t i = 0; i < sd_core.video.mixes.num && i < SD_MIXES_MAX; i++)
		record(OP_STATE_MIX, mix_index(sd_core.video.mixes.array[i]),
		       sd_core.video.mixes.array[i]->encoder_refs);

	current_run = NULL;
	free(paired_array);
	free(mix_array);
	memset(&sd_core, 0, sizeof(sd_core));
	for (size_t i = 0; i < SD_PAIRED_MAX; i++)
		free(state->paired[i]);
	for (size_t i = 0; i < SD_MIXES_MAX; i++)
		free(state->mixes[i]);
	free(state->encoder);
	free(state);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct sd_log *x, const struct sd_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < SD_LOG_MAX ? x->count : SD_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct sd_entry *a = &x->entries[i];
		const struct sd_entry *b = &y->entries[i];
		if (a->op != b->op || a->a != b->a || a->b != b->b)
			return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(shutdown_fn expected, shutdown_fn actual, const struct sd_script *s)
{
	struct sd_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run(&logs[0], expected, s);
	run(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > SD_LOG_MAX || logs[1].count > SD_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_shutdown_probe(shutdown_fn actual, const struct sd_script *script);
unsigned oracle_encoder_shutdown_mutants(void);
unsigned oracle_encoder_shutdown_mutant_probe(unsigned index, const struct sd_script *script);
size_t oracle_encoder_shutdown_script_size(void);

/* The script's size, so the Rust mirror's layout is checked. */
size_t oracle_encoder_shutdown_script_size(void)
{
	return sizeof(struct sd_script);
}

/* The original against the Rust export `actual`. */
unsigned oracle_encoder_shutdown_probe(shutdown_fn actual, const struct sd_script *script)
{
	return compare(oracle_obs_encoder_shutdown, actual, script);
}

unsigned oracle_encoder_shutdown_mutants(void)
{
	return SD_MUTANTS;
}

/* The original against planted mutant `index`; 1 when it differs. */
unsigned oracle_encoder_shutdown_mutant_probe(unsigned index, const struct sd_script *script)
{
	if (index >= SD_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_obs_encoder_shutdown, mutant_shutdown, script);
	current_shape = NULL;
	return result;
}
