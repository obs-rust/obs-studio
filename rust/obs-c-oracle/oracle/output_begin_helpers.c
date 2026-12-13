/* Tier 3 (#6713): the unchanged pair_encoders() and calculate_batch_size()
 * of libobs/obs-output-begin-helpers.c.h, renamed oracle_pair_encoders()
 * and oracle_calculate_batch_size(), on the C decisions of
 * oracle/output_begin.c, against the Rust exports
 * obs_output_begin_helpers_pair() and _batch_size().
 *
 * Both run over the same real-layout struct obs_output and up to four
 * struct obs_encoder. The exports reach them through the production
 * adapter (libobs/obs-output-begin-helpers-fields.c.h, compiled here under
 * its own names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of the init_mutex lock and unlock,
 * get_first_video_encoder_index(), obs_encoder_get_weak_encoder() (a
 * sentinel per encoder), obs_get_video_info(), the encoder getters (frame
 * rate divisor, sample rate, frame size), obs_output_get_name() and blog().
 * paired_encoders is a real DARRAY; every da_push_back() is recorded.
 *
 * Every encoder's active flag and paired_encoders hold decoys outside its
 * init_mutex: the lock stand-in puts the real ones in, the unlock stand-in
 * logs them and puts the decoys back (the decoy array has room, so a push
 * outside the lock lands there and shows). A read before the lock or a
 * push after the unlock changes the log. Each getter, the video info and
 * the log line log the batch size field as they see it. After the call the
 * log gets every encoder's flag, pairings and decoy. Planted mutants of the
 * originals run through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define BH_TLS __declspec(thread)
#else
#define BH_TLS _Thread_local
#endif

#define BH_LOG_MAX 40
#define BH_ENCODERS 4
#define BH_DECOY_NUM 5
#define BH_DECOY_CAP 32
#define BH_WEAK_BASE 0x1000
#define BH_PRE_PAIRED 0x7700

enum bh_op {
	OP_FIRST = 1,
	OP_LOCK,
	OP_UNLOCK,
	OP_WEAK,
	OP_VIDEO_INFO,
	OP_DIVISOR,
	OP_RATE,
	OP_FRAME,
	OP_LOG,
	OP_RESULT,
	OP_ENCODER,
	OP_PUSH,
};

/* One call as the Rust test scripts it. */
struct bh_script {
	uint64_t frame_size[BH_ENCODERS];
	uint32_t fps_num;
	uint32_t fps_den;
	uint32_t divisor[BH_ENCODERS];
	uint32_t sample_rate[BH_ENCODERS];
	/* An encoder index, or -1 for NULL. */
	int8_t video[MAX_OUTPUT_VIDEO_ENCODERS];
	int8_t audio[MAX_OUTPUT_AUDIO_ENCODERS];
	uint8_t active[BH_ENCODERS];
	/* Pairings an encoder already has. */
	uint8_t pre_paired[BH_ENCODERS];
	/* 0: pair_encoders(); 1: calculate_batch_size(). */
	uint8_t batch;
	uint8_t pad[7];
};

struct bh_entry {
	unsigned op;
	int64_t v[6];
};

struct bh_log {
	unsigned count;
	struct bh_entry entries[BH_LOG_MAX];
};

struct bh_truth {
	bool active;
	struct darray paired;
};

struct bh_run {
	struct bh_log *log;
	const struct bh_script *script;
	struct obs_output *output;
	struct obs_encoder *encoders[BH_ENCODERS];
	struct bh_truth truth[BH_ENCODERS];
	struct obs_weak_encoder **decoy[BH_ENCODERS];
	int locks;
};

static BH_TLS struct bh_run *current_run;

static void record(unsigned op, const int64_t v[6])
{
	struct bh_log *log = current_run->log;
	if (log->count < BH_LOG_MAX) {
		struct bh_entry *e = &log->entries[log->count];
		e->op = op;
		memcpy(e->v, v, sizeof(e->v));
	}
	log->count++;
}

static int64_t batch_field(void)
{
	return (int64_t)current_run->output->interleaver_max_batch_size;
}

static int index_of_encoder(const struct obs_encoder *encoder)
{
	for (int i = 0; i < BH_ENCODERS; i++)
		if (encoder == current_run->encoders[i])
			return i;
	return -1;
}

static int index_of_mutex(const pthread_mutex_t *mutex)
{
	for (int i = 0; i < BH_ENCODERS; i++)
		if (mutex == &current_run->encoders[i]->init_mutex)
			return i;
	return -1;
}

/* A weak reference's encoder, a pre-existing pairing (-2), or -1. */
static int64_t decode_weak(const struct obs_weak_encoder *weak)
{
	uintptr_t v = (uintptr_t)weak;
	if (v == BH_PRE_PAIRED)
		return -2;
	if (v >= BH_WEAK_BASE && v < BH_WEAK_BASE + BH_ENCODERS)
		return (int64_t)(v - BH_WEAK_BASE);
	return -1;
}

/* The encoder's real pairing state (real) or its decoy. */
static void put_state(int index, bool real)
{
	struct obs_encoder *e = current_run->encoders[index];
	const struct bh_truth *t = &current_run->truth[index];
	if (real) {
		e->active = t->active;
		e->paired_encoders.da = t->paired;
	} else {
		e->active = !t->active;
		e->paired_encoders.array = current_run->decoy[index];
		e->paired_encoders.capacity = BH_DECOY_CAP;
	}
}

static void take_state(int index)
{
	struct obs_encoder *e = current_run->encoders[index];
	struct bh_truth *t = &current_run->truth[index];
	t->active = e->active;
	t->paired = e->paired_encoders.da;
}

/* The decoy's num while the real array is in: kept aside. */
static BH_TLS size_t decoy_num[BH_ENCODERS];

static int bh_lock(pthread_mutex_t *mutex)
{
	struct bh_run *run = current_run;
	int index = index_of_mutex(mutex);
	int64_t v[6] = {index, run->locks, 0, 0, 0, 0};
	record(OP_LOCK, v);
	run->locks++;
	if (index >= 0) {
		decoy_num[index] = run->encoders[index]->paired_encoders.num;
		put_state(index, true);
	}
	return 0;
}

static int bh_unlock(pthread_mutex_t *mutex)
{
	struct bh_run *run = current_run;
	int index = index_of_mutex(mutex);
	run->locks--;
	if (index >= 0) {
		take_state(index);
		const struct bh_truth *t = &run->truth[index];
		int64_t last = t->paired.num
				       ? decode_weak(((struct obs_weak_encoder **)t->paired.array)[t->paired.num - 1])
				       : -1;
		int64_t v[6] = {index, run->locks, t->active, (int64_t)t->paired.num, last, 0};
		record(OP_UNLOCK, v);
		put_state(index, false);
		run->encoders[index]->paired_encoders.num = decoy_num[index];
	} else {
		int64_t v[6] = {index, run->locks, 0, 0, 0, 0};
		record(OP_UNLOCK, v);
	}
	return 0;
}

/* get_first_video_encoder_index() of obs-output.c.h, recorded. */
static bool get_first_video_encoder_index(const struct obs_output *output, size_t *index)
{
	int64_t v[6] = {current_run->locks, 0, 0, 0, 0, 0};
	record(OP_FIRST, v);
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (output->video_encoders[i]) {
			*index = i;
			return true;
		}
	}
	return false;
}

static obs_weak_encoder_t *bh_weak(obs_encoder_t *encoder)
{
	int index = index_of_encoder(encoder);
	int64_t v[6] = {index, current_run->locks, 0, 0, 0, 0};
	record(OP_WEAK, v);
	return (obs_weak_encoder_t *)(uintptr_t)(BH_WEAK_BASE + index);
}

/* da_push_back(), recorded when onto an encoder's paired_encoders. */
static size_t bh_push(struct darray *da, size_t element_size, const void *item)
{
	int index = -1;
	for (int i = 0; i < BH_ENCODERS; i++)
		if (da == &current_run->encoders[i]->paired_encoders.da)
			index = i;
	/* The original's own array of intervals is not an encoder's. */
	if (index >= 0) {
		obs_weak_encoder_t *const *weak = item;
		int64_t v[6] = {index, decode_weak(*weak), current_run->locks, 0, 0, 0};
		record(OP_PUSH, v);
	}
	return darray_push_back(element_size, da, item);
}

static bool bh_video_info(struct obs_video_info *ovi)
{
	int64_t v[6] = {batch_field(), current_run->locks, 0, 0, 0, 0};
	record(OP_VIDEO_INFO, v);
	ovi->fps_num = current_run->script->fps_num;
	ovi->fps_den = current_run->script->fps_den;
	return true;
}

static uint32_t bh_divisor(const obs_encoder_t *encoder)
{
	int index = index_of_encoder(encoder);
	int64_t v[6] = {index, batch_field(), 0, 0, 0, 0};
	record(OP_DIVISOR, v);
	return current_run->script->divisor[index];
}

static uint32_t bh_rate(const obs_encoder_t *encoder)
{
	int index = index_of_encoder(encoder);
	int64_t v[6] = {index, batch_field(), 0, 0, 0, 0};
	record(OP_RATE, v);
	return current_run->script->sample_rate[index];
}

static size_t bh_frame(const obs_encoder_t *encoder)
{
	int index = index_of_encoder(encoder);
	int64_t v[6] = {index, batch_field(), 0, 0, 0, 0};
	record(OP_FRAME, v);
	return (size_t)current_run->script->frame_size[index];
}

static const char *bh_name(const obs_output_t *output)
{
	return output == current_run->output ? "bh-output" : "other";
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

/* The format attribute of blog() in util/base.h (gnu_printf on MinGW,
 * whose printf archetype is the MS one without %zu). */
#if defined(__MINGW32__)
static void bh_blog(int level, const char *format, ...) __attribute__((__format__(__gnu_printf__, 2, 3)));
#elif defined(__GNUC__) || defined(__clang__)
static void bh_blog(int level, const char *format, ...) __attribute__((__format__(__printf__, 2, 3)));
#endif
static void bh_blog(int level, const char *format, ...)
{
	char text[256];
	va_list args;
	va_start(args, format);
	vsnprintf(text, sizeof(text), format, args);
	va_end(args);
	int64_t v[6] = {level, text_hash(text), batch_field(), current_run->locks, 0, 0};
	record(OP_LOG, v);
}

/* The C decisions the originals call. */
uint64_t oracle_obs_output_begin_video_interval(uint32_t fps_num, uint32_t fps_den, uint32_t frame_rate_divisor);
uint64_t oracle_obs_output_begin_audio_interval(uint32_t sample_rate, size_t frame_size);
size_t oracle_obs_output_begin_batch_size(const uint64_t *intervals, size_t num);
bool oracle_obs_output_begin_pair_video(bool video_active);
bool oracle_obs_output_begin_pair_audio(bool audio_active, size_t paired_num);

/* The originals and the adapter, their calls the stand-ins. */
/* windows-gnu builds the oracle with -Dpthread_*=oracle_pthread_*. */
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock bh_lock
#define pthread_mutex_unlock bh_unlock
#define obs_encoder_get_weak_encoder bh_weak
#define obs_get_video_info bh_video_info
#define obs_encoder_get_frame_rate_divisor bh_divisor
#define obs_encoder_get_sample_rate bh_rate
#define obs_encoder_get_frame_size bh_frame
#define obs_output_get_name bh_name
#define blog bh_blog
#undef da_push_back
#define da_push_back(v, item) bh_push(&(v).da, sizeof(*(v).array), item)

/* The production adapter the Rust exports call, under its real names. */
#include "libobs/obs-output-begin-helpers-fields.c.h"

/* The originals, on the C decisions. */
#define obs_output_begin_video_interval oracle_obs_output_begin_video_interval
#define obs_output_begin_audio_interval oracle_obs_output_begin_audio_interval
#define obs_output_begin_batch_size oracle_obs_output_begin_batch_size
#define obs_output_begin_pair_video oracle_obs_output_begin_pair_video
#define obs_output_begin_pair_audio oracle_obs_output_begin_pair_audio
#define pair_encoders oracle_pair_encoders
#define calculate_batch_size oracle_calculate_batch_size
#include "libobs/obs-output-begin-helpers.c.h"
#undef calculate_batch_size
#undef pair_encoders

/* Planted mutants of the originals, each one change. */
struct mutant_shape {
	bool no_video_lock;
	bool video_active_before_lock;
	bool audio_check_before_lock;
	bool weak_video_first;
	bool push_audio_first;
	bool push_video_side_only;
	bool ignore_paired;
	bool unlock_video_early;
	bool active_no_unlock;
	bool first_audio_only;
	bool last_video;
	bool no_zero;
	bool skip_audio;
	bool log_before_store;
	bool frame_before_rate;
	bool audio_first;
};

static BH_TLS const struct mutant_shape *current_shape;

static void mutant_pair(obs_output_t *output)
{
	const struct mutant_shape *m = current_shape;
	size_t first_venc_idx;
	if (!get_first_video_encoder_index(output, &first_venc_idx))
		return;
	if (m->last_video) {
		for (size_t i = MAX_OUTPUT_VIDEO_ENCODERS; i > 0; i--) {
			if (output->video_encoders[i - 1]) {
				first_venc_idx = i - 1;
				break;
			}
		}
	}
	struct obs_encoder *video = output->video_encoders[first_venc_idx];

	bool video_active = video->active;
	if (!m->no_video_lock)
		pthread_mutex_lock(&video->init_mutex);
	if (!m->video_active_before_lock)
		video_active = video->active;
	if (!obs_output_begin_pair_video(video_active)) {
		if (!m->no_video_lock && !m->active_no_unlock)
			pthread_mutex_unlock(&video->init_mutex);
		return;
	}
	if (m->unlock_video_early && !m->no_video_lock)
		pthread_mutex_unlock(&video->init_mutex);

	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		struct obs_encoder *audio = output->audio_encoders[i];
		if (!audio)
			continue;

		bool can =
			obs_output_begin_pair_audio(audio->active, m->ignore_paired ? 0 : audio->paired_encoders.num);
		pthread_mutex_lock(&audio->init_mutex);
		if (!m->audio_check_before_lock)
			can = obs_output_begin_pair_audio(audio->active,
							  m->ignore_paired ? 0 : audio->paired_encoders.num);
		if (can) {
			obs_weak_encoder_t *weak_audio, *weak_video;
			if (m->weak_video_first) {
				weak_video = obs_encoder_get_weak_encoder(video);
				weak_audio = obs_encoder_get_weak_encoder(audio);
			} else {
				weak_audio = obs_encoder_get_weak_encoder(audio);
				weak_video = obs_encoder_get_weak_encoder(video);
			}
			if (m->push_audio_first && !m->push_video_side_only)
				da_push_back(audio->paired_encoders, &weak_video);
			da_push_back(video->paired_encoders, &weak_audio);
			if (!m->push_audio_first && !m->push_video_side_only)
				da_push_back(audio->paired_encoders, &weak_video);
		}
		pthread_mutex_unlock(&audio->init_mutex);
		if (m->first_audio_only)
			break;
	}
	if (!m->unlock_video_early && !m->no_video_lock)
		pthread_mutex_unlock(&video->init_mutex);
}

static void mutant_video_intervals(struct obs_output *output, const struct obs_video_info *ovi, uint64_t *intervals,
				   size_t *num)
{
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if (!output->video_encoders[i])
			continue;
		intervals[(*num)++] = obs_output_begin_video_interval(
			ovi->fps_num, ovi->fps_den, obs_encoder_get_frame_rate_divisor(output->video_encoders[i]));
	}
}

static void mutant_audio_intervals(struct obs_output *output, uint64_t *intervals, size_t *num)
{
	const struct mutant_shape *m = current_shape;
	if (m->skip_audio)
		return;
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		if (!output->audio_encoders[i])
			continue;
		uint32_t sample_rate;
		size_t frame_size;
		if (m->frame_before_rate) {
			frame_size = obs_encoder_get_frame_size(output->audio_encoders[i]);
			sample_rate = obs_encoder_get_sample_rate(output->audio_encoders[i]);
		} else {
			sample_rate = obs_encoder_get_sample_rate(output->audio_encoders[i]);
			frame_size = obs_encoder_get_frame_size(output->audio_encoders[i]);
		}
		intervals[(*num)++] = obs_output_begin_audio_interval(sample_rate, frame_size);
	}
}

static void mutant_batch(struct obs_output *output)
{
	const struct mutant_shape *m = current_shape;
	if (!m->no_zero)
		output->interleaver_max_batch_size = 0;

	struct obs_video_info ovi;
	obs_get_video_info(&ovi);
	uint64_t intervals[MAX_OUTPUT_VIDEO_ENCODERS + MAX_OUTPUT_AUDIO_ENCODERS];
	size_t num = 0;
	if (m->audio_first) {
		mutant_audio_intervals(output, intervals, &num);
		mutant_video_intervals(output, &ovi, intervals, &num);
	} else {
		mutant_video_intervals(output, &ovi, intervals, &num);
		mutant_audio_intervals(output, intervals, &num);
	}

	size_t size = obs_output_begin_batch_size(intervals, num);
	if (!m->log_before_store)
		output->interleaver_max_batch_size = size;
	blog(LOG_DEBUG, "Maximum interleaver batch size for '%s' calculated to be %zu packets",
	     obs_output_get_name(output), output->interleaver_max_batch_size);
	if (m->log_before_store)
		output->interleaver_max_batch_size = size;
}

static void mutant_body(obs_output_t *output)
{
	if (current_run->script->batch)
		mutant_batch(output);
	else
		mutant_pair(output);
}

#undef da_push_back
#define da_push_back(v, item) darray_push_back(sizeof(*(v).array), &(v).da, item)
#undef blog
#undef obs_output_get_name
#undef obs_encoder_get_frame_size
#undef obs_encoder_get_sample_rate
#undef obs_encoder_get_frame_rate_divisor
#undef obs_get_video_info
#undef obs_encoder_get_weak_encoder
#undef pthread_mutex_unlock
#undef pthread_mutex_lock

#define BH_MUTANTS 16

static const struct mutant_shape shapes[BH_MUTANTS] = {
	{.no_video_lock = true},
	{.video_active_before_lock = true},
	{.audio_check_before_lock = true},
	{.weak_video_first = true},
	{.push_audio_first = true},
	{.push_video_side_only = true},
	{.ignore_paired = true},
	{.unlock_video_early = true},
	{.active_no_unlock = true},
	{.first_audio_only = true},
	{.last_video = true},
	{.no_zero = true},
	{.skip_audio = true},
	{.log_before_store = true},
	{.frame_before_rate = true},
	{.audio_first = true},
};

typedef void (*helper_fn)(obs_output_t *output);

static void original_body(obs_output_t *output)
{
	if (current_run->script->batch)
		oracle_calculate_batch_size(output);
	else
		oracle_pair_encoders(output);
}

static void run_script(struct bh_log *log, helper_fn fn, const struct bh_script *s)
{
	struct bh_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->output = calloc(1, sizeof(struct obs_output));
	if (!run->output)
		abort();
	run->output->interleaver_max_batch_size = 77;
	for (int i = 0; i < BH_ENCODERS; i++) {
		run->encoders[i] = calloc(1, sizeof(struct obs_encoder));
		run->decoy[i] = calloc(BH_DECOY_CAP, sizeof(struct obs_weak_encoder *));
		if (!run->encoders[i] || !run->decoy[i])
			abort();
	}
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		run->output->video_encoders[i] = s->video[i] >= 0 ? run->encoders[s->video[i] % BH_ENCODERS] : NULL;
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		run->output->audio_encoders[i] = s->audio[i] >= 0 ? run->encoders[s->audio[i] % BH_ENCODERS] : NULL;

	current_run = run;
	for (int i = 0; i < BH_ENCODERS; i++) {
		struct obs_encoder *e = run->encoders[i];
		for (uint8_t k = 0; k < s->pre_paired[i]; k++) {
			obs_weak_encoder_t *pre = (obs_weak_encoder_t *)(uintptr_t)BH_PRE_PAIRED;
			da_push_back(e->paired_encoders, &pre);
		}
		run->truth[i].active = s->active[i] != 0;
		run->truth[i].paired = e->paired_encoders.da;
		e->paired_encoders.num = BH_DECOY_NUM;
		put_state(i, false);
	}

	fn(run->output);

	int64_t v[6] = {run->locks, batch_field(), 0, 0, 0, 0};
	record(OP_RESULT, v);
	for (int i = 0; i < BH_ENCODERS; i++) {
		const struct bh_truth *t = &run->truth[i];
		const struct obs_weak_encoder *const *array = (const struct obs_weak_encoder *const *)t->paired.array;
		int64_t list = 0;
		for (size_t k = 0; k < t->paired.num; k++)
			list = list * 8 + decode_weak(array[k]) + 3;
		const struct obs_encoder *e = run->encoders[i];
		int64_t r[6] = {i, e->active, t->active, (int64_t)t->paired.num, list, (int64_t)e->paired_encoders.num};
		record(OP_ENCODER, r);
	}
	current_run = NULL;

	for (int i = 0; i < BH_ENCODERS; i++) {
		bfree(run->truth[i].paired.array);
		free(run->decoy[i]);
		free(run->encoders[i]);
	}
	free(run->output);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct bh_log *x, const struct bh_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < BH_LOG_MAX ? x->count : BH_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct bh_entry *a = &x->entries[i];
		const struct bh_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 6; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(helper_fn expected, helper_fn actual, const struct bh_script *s)
{
	struct bh_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > BH_LOG_MAX || logs[1].count > BH_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_begin_helpers_probe(helper_fn pair, helper_fn batch, const struct bh_script *script);
unsigned oracle_output_begin_helpers_mutants(void);
unsigned oracle_output_begin_helpers_mutant_probe(unsigned index, const struct bh_script *script);
size_t oracle_output_begin_helpers_script_size(void);
unsigned oracle_output_begin_helpers_log(helper_fn fn, const struct bh_script *script, int64_t out[BH_LOG_MAX][7]);

size_t oracle_output_begin_helpers_script_size(void)
{
	return sizeof(struct bh_script);
}

/* The originals against the Rust exports (pair or batch size, as the
 * script says). */
unsigned oracle_output_begin_helpers_probe(helper_fn pair, helper_fn batch, const struct bh_script *script)
{
	return compare(original_body, script->batch ? batch : pair, script);
}

/* One run's log (op, then its six values), for the Rust test to read; the
 * entry count. fn NULL runs the original. */
unsigned oracle_output_begin_helpers_log(helper_fn fn, const struct bh_script *script, int64_t out[BH_LOG_MAX][7])
{
	struct bh_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, fn ? fn : original_body, script);
	unsigned count = log->count < BH_LOG_MAX ? log->count : BH_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 6; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

unsigned oracle_output_begin_helpers_mutants(void)
{
	return BH_MUTANTS;
}

/* The originals against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_output_begin_helpers_mutant_probe(unsigned index, const struct bh_script *script)
{
	if (index >= BH_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(original_body, mutant_body, script);
	current_shape = NULL;
	return result;
}
