/* Tier 3 (#6710): the unchanged obs_encoded_output_pause() and
 * obs_raw_output_pause() of libobs/obs-output-pause-bodies.c.h, renamed
 * oracle_obs_encoded_output_pause() and oracle_obs_raw_output_pause(), on
 * the C decisions of oracle/output_pause.c, against the Rust exports
 * obs_output_pause_bodies_encoded() and _raw().
 *
 * Both run over the same real-layout struct obs_output and up to four
 * struct obs_encoder. The exports reach them through the production
 * adapter (libobs/obs-output-pause-bodies-fields.c.h, compiled here under
 * its own names, the one definition of each adapter in the oracle library).
 * Recording stand-ins take the place of the pause mutexes' lock and unlock,
 * get_first_video_encoder_index() and os_gettime_ns(); the core frame
 * interval is read from a stand-in core.
 *
 * Every pause record holds decoys outside its lock: the lock stand-in puts
 * the record's real values in, the unlock stand-in logs them with the
 * encoder's paused flag and puts the decoys back. A record read before its
 * lock or written after its unlock changes the log. After the call the log
 * gets the result and every record. Planted mutants of the originals run
 * through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include "pause_record.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define PB_TLS __declspec(thread)
#else
#define PB_TLS _Thread_local
#endif

#define PB_LOG_MAX 32
#define PB_ENCODERS 4
/* Records 0..3: the encoders; 4: the output. */
#define PB_RECORDS (PB_ENCODERS + 1)
#define PB_OUTPUT PB_ENCODERS

static const uint64_t decoy = 0x5a5a5a5a5a5a5a5aULL;

enum pb_op {
	OP_LOCK = 1,
	OP_UNLOCK,
	OP_FIRST,
	OP_NOW,
	OP_RESULT,
	OP_RECORD,
};

/* One call as the Rust test scripts it. */
struct pb_script {
	uint64_t last[PB_RECORDS];
	uint64_t start[PB_RECORDS];
	uint64_t end[PB_RECORDS];
	uint64_t offset[PB_RECORDS];
	uint64_t interval;
	uint64_t now;
	/* An encoder index, or -1 for NULL. */
	int8_t video[MAX_OUTPUT_VIDEO_ENCODERS];
	int8_t audio[MAX_OUTPUT_AUDIO_ENCODERS];
	uint8_t paused[PB_ENCODERS];
	uint8_t raw;
	uint8_t pause;
	uint8_t pad[2];
};

struct pb_entry {
	unsigned op;
	int64_t v[6];
};

struct pb_log {
	unsigned count;
	struct pb_entry entries[PB_LOG_MAX];
};

struct pb_rec {
	uint64_t last, start, end, offset;
};

struct pb_run {
	struct pb_log *log;
	const struct pb_script *script;
	struct obs_output *output;
	struct obs_encoder *encoders[PB_ENCODERS];
	struct obs_core *core;
	struct pb_rec truth[PB_RECORDS];
	int locks;
};

static PB_TLS struct pb_run *current_run;

static void record(unsigned op, const int64_t v[6])
{
	struct pb_log *log = current_run->log;
	if (log->count < PB_LOG_MAX) {
		struct pb_entry *e = &log->entries[log->count];
		e->op = op;
		memcpy(e->v, v, sizeof(e->v));
	}
	log->count++;
}

static struct pause_data *pause_of(int index)
{
	return index == PB_OUTPUT ? &current_run->output->pause : &current_run->encoders[index]->pause;
}

static int index_of(const pthread_mutex_t *mutex)
{
	for (int i = 0; i < PB_RECORDS; i++)
		if (mutex == &pause_of(i)->mutex)
			return i;
	return -1;
}

/* The record's real values (real) or their decoys. */
static void put_record(int index, bool real)
{
	struct pause_data *p = pause_of(index);
	const struct pb_rec *t = &current_run->truth[index];
	uint64_t x = real ? 0 : decoy;
	p->last_video_ts = t->last ^ x;
	p->ts_start = t->start ^ x;
	p->ts_end = t->end ^ x;
	p->ts_offset = t->offset ^ x;
}

static void take_record(int index)
{
	const struct pause_data *p = pause_of(index);
	struct pb_rec *t = &current_run->truth[index];
	t->last = p->last_video_ts;
	t->start = p->ts_start;
	t->end = p->ts_end;
	t->offset = p->ts_offset;
}

static int64_t paused_of(int index)
{
	return index == PB_OUTPUT ? -1 : (int64_t)current_run->encoders[index]->paused;
}

static int pb_lock(pthread_mutex_t *mutex)
{
	struct pb_run *run = current_run;
	int index = index_of(mutex);
	int64_t v[6] = {index, run->locks, 0, 0, 0, 0};
	record(OP_LOCK, v);
	run->locks++;
	if (index >= 0)
		put_record(index, true);
	return 0;
}

static int pb_unlock(pthread_mutex_t *mutex)
{
	struct pb_run *run = current_run;
	int index = index_of(mutex);
	run->locks--;
	if (index >= 0) {
		take_record(index);
		const struct pb_rec *t = &run->truth[index];
		int64_t v[6] = {index,           run->locks,         (int64_t)t->start,
				(int64_t)t->end, (int64_t)t->offset, paused_of(index)};
		record(OP_UNLOCK, v);
		put_record(index, false);
	} else {
		int64_t v[6] = {index, run->locks, 0, 0, 0, 0};
		record(OP_UNLOCK, v);
	}
	return 0;
}

static uint64_t pb_now(void)
{
	int64_t v[6] = {current_run->locks, 0, 0, 0, 0, 0};
	record(OP_NOW, v);
	return current_run->script->now;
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

/* The C decisions the originals call. */
void oracle_obs_output_pause_lock_set(const uintptr_t video[OBS_OUTPUT_PAUSE_MAX_VIDEO_ENCODERS],
				      const uintptr_t audio[OBS_OUTPUT_PAUSE_MAX_AUDIO_ENCODERS], uint32_t *video_lock,
				      uint32_t *audio_lock);
uint64_t oracle_obs_output_pause_closest_ts(uint64_t last_video_ts, uint64_t interval, uint64_t now);
bool oracle_obs_output_pause_started(uint64_t ts_start);
bool oracle_obs_output_pause_ended(uint64_t ts_end);
uint64_t oracle_obs_output_pause_offset(uint64_t ts_offset, uint64_t ts_start, uint64_t ts_end);

/* The originals and the adapter, their calls the stand-ins. */
/* windows-gnu builds the oracle with -Dpthread_*=oracle_pthread_*. */
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock pb_lock
#define pthread_mutex_unlock pb_unlock
#define os_gettime_ns pb_now
#define obs (current_run->core)

/* The production adapter the Rust exports call, under its real names. */
#include "libobs/obs-output-pause-bodies-fields.c.h"

/* The originals, on the C decisions. */
#define obs_output_pause_lock_set oracle_obs_output_pause_lock_set
#define obs_output_pause_closest_ts oracle_obs_output_pause_closest_ts
#define obs_output_pause_started oracle_obs_output_pause_started
#define obs_output_pause_ended oracle_obs_output_pause_ended
#define obs_output_pause_offset oracle_obs_output_pause_offset
#define obs_encoded_output_pause oracle_obs_encoded_output_pause
#define obs_raw_output_pause oracle_obs_raw_output_pause
#include "libobs/obs-output-pause-bodies.c.h"
#undef obs_raw_output_pause
#undef obs_encoded_output_pause

/* Planted mutants of the originals, each one change. */
struct mutant_shape {
	bool audio_first;
	bool unlock_forward;
	bool no_video_succeeds;
	bool ts_before_lock;
	bool skip_audio_check;
	bool no_paused_flag;
	bool write_before_audio_check;
	bool start_for_unpause;
	bool raw_no_lock;
	bool raw_start_check_for_unpause;
	bool raw_write_after_unlock;
	bool now_twice;
};

static PB_TLS const struct mutant_shape *current_shape;

static void mutant_lock_all(obs_encoder_t **venc, obs_encoder_t **aenc, uint32_t vlock, uint32_t alock, bool audio)
{
	if (audio) {
		for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
			if (alock & ((uint32_t)1 << i))
				pthread_mutex_lock(&aenc[i]->pause.mutex);
	} else {
		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
			if (vlock & ((uint32_t)1 << i))
				pthread_mutex_lock(&venc[i]->pause.mutex);
	}
}

static void mutant_set(obs_encoder_t *e, bool pause, uint64_t ts)
{
	const struct mutant_shape *m = current_shape;
	if (!m->no_paused_flag)
		os_atomic_set_bool(&e->paused, pause);
	if (pause || m->start_for_unpause)
		e->pause.ts_start = ts;
	else
		end_pause(&e->pause, ts);
}

static bool mutant_encoded(obs_output_t *output, bool pause)
{
	const struct mutant_shape *m = current_shape;
	obs_encoder_t *venc[MAX_OUTPUT_VIDEO_ENCODERS];
	obs_encoder_t *aenc[MAX_OUTPUT_AUDIO_ENCODERS];
	uintptr_t venc_id[MAX_OUTPUT_VIDEO_ENCODERS];
	uintptr_t aenc_id[MAX_OUTPUT_AUDIO_ENCODERS];
	uint32_t vlock, alock;
	uint64_t closest_v_ts = 0;
	bool success = false;

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		venc[i] = output->video_encoders[i];
		venc_id[i] = (uintptr_t)venc[i];
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
		aenc[i] = output->audio_encoders[i];
		aenc_id[i] = (uintptr_t)aenc[i];
	}
	obs_output_pause_lock_set(venc_id, aenc_id, &vlock, &alock);

	size_t first = 0;
	if (m->ts_before_lock && get_first_video_encoder_index(output, &first))
		closest_v_ts = get_closest_v_ts(&venc[first]->pause);

	mutant_lock_all(venc, aenc, vlock, alock, m->audio_first);
	mutant_lock_all(venc, aenc, vlock, alock, !m->audio_first);

	if (!m->ts_before_lock) {
		if (!get_first_video_encoder_index(output, &first)) {
			success = m->no_video_succeeds;
			goto fail;
		}
		closest_v_ts = get_closest_v_ts(&venc[first]->pause);
		if (m->now_twice)
			closest_v_ts = get_closest_v_ts(&venc[first]->pause);
	} else if (!venc[first]) {
		goto fail;
	}

	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++) {
		if ((vlock & ((uint32_t)1 << i)) &&
		    !(pause ? pause_can_start(&venc[i]->pause) : pause_can_stop(&venc[i]->pause)))
			goto fail;
	}
	if (m->write_before_audio_check) {
		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
			if (vlock & ((uint32_t)1 << i))
				mutant_set(venc[i], pause, closest_v_ts);
	}
	if (!m->skip_audio_check) {
		for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++) {
			if ((alock & ((uint32_t)1 << i)) &&
			    !(pause ? pause_can_start(&aenc[i]->pause) : pause_can_stop(&aenc[i]->pause)))
				goto fail;
		}
	}
	if (!m->write_before_audio_check) {
		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
			if (vlock & ((uint32_t)1 << i))
				mutant_set(venc[i], pause, closest_v_ts);
	}
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		if (alock & ((uint32_t)1 << i))
			mutant_set(aenc[i], pause, closest_v_ts);
	success = true;

fail:
	if (m->unlock_forward) {
		for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
			if (vlock & ((uint32_t)1 << i))
				pthread_mutex_unlock(&venc[i]->pause.mutex);
		for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
			if (alock & ((uint32_t)1 << i))
				pthread_mutex_unlock(&aenc[i]->pause.mutex);
	} else {
		for (size_t i = MAX_OUTPUT_AUDIO_ENCODERS; i > 0; i--)
			if (alock & ((uint32_t)1 << (i - 1)))
				pthread_mutex_unlock(&aenc[i - 1]->pause.mutex);
		for (size_t i = MAX_OUTPUT_VIDEO_ENCODERS; i > 0; i--)
			if (vlock & ((uint32_t)1 << (i - 1)))
				pthread_mutex_unlock(&venc[i - 1]->pause.mutex);
	}
	return success;
}

static bool mutant_raw(obs_output_t *output, bool pause)
{
	const struct mutant_shape *m = current_shape;
	bool success;
	uint64_t closest_v_ts;

	if (!m->raw_no_lock)
		pthread_mutex_lock(&output->pause.mutex);
	closest_v_ts = get_closest_v_ts(&output->pause);
	if (m->now_twice)
		closest_v_ts = get_closest_v_ts(&output->pause);
	if (pause || m->raw_start_check_for_unpause)
		success = pause_can_start(&output->pause);
	else
		success = pause_can_stop(&output->pause);
	if (!m->raw_write_after_unlock && success) {
		if (pause)
			output->pause.ts_start = closest_v_ts;
		else
			end_pause(&output->pause, closest_v_ts);
	}
	if (!m->raw_no_lock)
		pthread_mutex_unlock(&output->pause.mutex);
	if (m->raw_write_after_unlock && success) {
		if (pause)
			output->pause.ts_start = closest_v_ts;
		else
			end_pause(&output->pause, closest_v_ts);
	}
	return success;
}

static bool mutant_body(obs_output_t *output, bool pause)
{
	return current_run->script->raw ? mutant_raw(output, pause) : mutant_encoded(output, pause);
}

#undef obs
#undef os_gettime_ns
#undef pthread_mutex_unlock
#undef pthread_mutex_lock

#define PB_MUTANTS 12

static const struct mutant_shape shapes[PB_MUTANTS] = {
	{.audio_first = true},
	{.unlock_forward = true},
	{.no_video_succeeds = true},
	{.ts_before_lock = true},
	{.skip_audio_check = true},
	{.no_paused_flag = true},
	{.write_before_audio_check = true},
	{.start_for_unpause = true},
	{.raw_no_lock = true},
	{.raw_start_check_for_unpause = true},
	{.raw_write_after_unlock = true},
	{.now_twice = true},
};

typedef bool (*body_fn)(obs_output_t *output, bool pause);

static bool original_body(obs_output_t *output, bool pause)
{
	return current_run->script->raw ? oracle_obs_raw_output_pause(output, pause)
					: oracle_obs_encoded_output_pause(output, pause);
}

/* The Rust owner of the pause record locks through the same recorder. */
static const struct oracle_pause_record_hooks pause_hooks = {pb_lock, pb_unlock};

static void run_script(struct pb_log *log, body_fn fn, const struct pb_script *s)
{
	struct pb_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->output = calloc(1, sizeof(struct obs_output));
	run->core = calloc(1, sizeof(struct obs_core));
	if (!run->output || !run->core)
		abort();
	for (int i = 0; i < PB_ENCODERS; i++) {
		run->encoders[i] = calloc(1, sizeof(struct obs_encoder));
		if (!run->encoders[i])
			abort();
		run->encoders[i]->paused = s->paused[i] != 0;
	}
	run->core->video.video_frame_interval_ns = s->interval;
	for (size_t i = 0; i < MAX_OUTPUT_VIDEO_ENCODERS; i++)
		run->output->video_encoders[i] = s->video[i] >= 0 ? run->encoders[s->video[i] % PB_ENCODERS] : NULL;
	for (size_t i = 0; i < MAX_OUTPUT_AUDIO_ENCODERS; i++)
		run->output->audio_encoders[i] = s->audio[i] >= 0 ? run->encoders[s->audio[i] % PB_ENCODERS] : NULL;

	current_run = run;
	oracle_pause_record_set(&pause_hooks);
	for (int i = 0; i < PB_RECORDS; i++) {
		run->truth[i] = (struct pb_rec){s->last[i], s->start[i], s->end[i], s->offset[i]};
		put_record(i, false);
	}

	bool result = fn(run->output, s->pause != 0);

	int64_t v[6] = {result, run->locks, 0, 0, 0, 0};
	record(OP_RESULT, v);
	for (int i = 0; i < PB_RECORDS; i++) {
		const struct pb_rec *t = &run->truth[i];
		int64_t r[6] = {i,           (int64_t)t->last, (int64_t)t->start, (int64_t)t->end, (int64_t)t->offset,
				paused_of(i)};
		record(OP_RECORD, r);
	}
	current_run = NULL;
	oracle_pause_record_set(NULL);

	for (int i = 0; i < PB_ENCODERS; i++)
		free(run->encoders[i]);
	free(run->core);
	free(run->output);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct pb_log *x, const struct pb_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < PB_LOG_MAX ? x->count : PB_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct pb_entry *a = &x->entries[i];
		const struct pb_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 6; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(body_fn expected, body_fn actual, const struct pb_script *s)
{
	struct pb_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > PB_LOG_MAX || logs[1].count > PB_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_output_pause_bodies_probe(body_fn encoded, body_fn raw, const struct pb_script *script);
unsigned oracle_output_pause_bodies_mutants(void);
unsigned oracle_output_pause_bodies_mutant_probe(unsigned index, const struct pb_script *script);
size_t oracle_output_pause_bodies_script_size(void);
unsigned oracle_output_pause_bodies_log(body_fn fn, const struct pb_script *script, int64_t out[PB_LOG_MAX][7]);

size_t oracle_output_pause_bodies_script_size(void)
{
	return sizeof(struct pb_script);
}

/* The originals against the Rust exports (encoded or raw, as the script
 * says). */
unsigned oracle_output_pause_bodies_probe(body_fn encoded, body_fn raw, const struct pb_script *script)
{
	return compare(original_body, script->raw ? raw : encoded, script);
}

/* One run's log (op, then its six values), for the Rust test to read; the
 * entry count. fn NULL runs the original. */
unsigned oracle_output_pause_bodies_log(body_fn fn, const struct pb_script *script, int64_t out[PB_LOG_MAX][7])
{
	struct pb_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, fn ? fn : original_body, script);
	unsigned count = log->count < PB_LOG_MAX ? log->count : PB_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 6; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

unsigned oracle_output_pause_bodies_mutants(void)
{
	return PB_MUTANTS;
}

/* The originals against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_output_pause_bodies_mutant_probe(unsigned index, const struct pb_script *script)
{
	if (index >= PB_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(original_body, mutant_body, script);
	current_shape = NULL;
	return result;
}
