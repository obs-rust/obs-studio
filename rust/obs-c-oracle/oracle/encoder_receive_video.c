/* Tier 3 (#6693): the unchanged receive_video() of
 * libobs/obs-encoder-receive-video.c.h, renamed oracle_receive_video(),
 * against the Rust export.
 *
 * Both run over the same real-layout objects: a struct obs_encoder with a
 * group (or none) and its start timestamp, start_ts, first_received, up to
 * three paired encoders behind weak references (each gone or alive, with
 * its first_received and first_raw_ts), cur_pts, a timebase and a frame
 * rate divisor, and a struct video_data with planes and a timestamp. The
 * export reaches them through the production adapter
 * (libobs/obs-encoder-receive-video-fields.c.h, compiled here under its
 * own names, the one definition of each adapter in the oracle library).
 * The audio start decisions are the C originals
 * (oracle/encoder_audio_start.c). Recording stand-ins take the place of
 * profile_start() and profile_end() (the name's text), the group mutex's
 * lock and unlock, os_atomic_load_bool() and os_atomic_set_bool() (which
 * flag), obs_weak_encoder_get_encoder() and obs_encoder_release() (which
 * paired encoder), video_pause_check() (the pause record and the time),
 * handle_encoder_group_reconfigure_request() and do_encode() (the encode
 * frame field by field, whether its timestamp pointer is the frame's own,
 * and start_ts and start_ts_set then). After the call the log gets
 * start_ts, start_ts_set, cur_pts and the references still held. Planted
 * mutants of the original run through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "encoder_group.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define RV_TLS __declspec(thread)
#else
#define RV_TLS _Thread_local
#endif

#define RV_LOG_MAX 48
#define RV_PAIRED_MAX 3

enum rv_op {
	OP_PROFILE_START = 1,
	OP_PROFILE_END,
	OP_LOCK,
	OP_UNLOCK,
	OP_LOAD,
	OP_STORE,
	OP_GET,
	OP_RELEASE,
	OP_PAUSE,
	OP_RECONFIGURE,
	OP_ENCODE,
	OP_RESULT,
};

/* One call as the Rust test scripts it. */
struct rv_script {
	uint64_t timestamp;
	uint64_t start_ts;
	uint64_t group_start;
	int64_t cur_pts;
	uint64_t first_raw_ts[RV_PAIRED_MAX];
	uint32_t timebase_num;
	uint32_t divisor;
	uint8_t has_group;
	uint8_t first_received;
	uint8_t paired_num;
	/* Bit i: paired encoder i is alive. */
	uint8_t alive;
	/* Bit i: paired encoder i has received its first frame. */
	uint8_t paired_received;
	uint8_t pause;
	uint8_t success;
	uint8_t pad;
};

struct rv_entry {
	unsigned op;
	int64_t v[4];
};

struct rv_log {
	unsigned count;
	struct rv_entry entries[RV_LOG_MAX];
};

struct rv_run {
	struct rv_log *log;
	const struct rv_script *script;
	struct obs_encoder *encoder;
	struct obs_encoder_group *group;
	struct obs_encoder *paired[RV_PAIRED_MAX];
	struct obs_weak_encoder weak[RV_PAIRED_MAX];
	struct video_data *frame;
	int held;
};

static RV_TLS struct rv_run *current_run;

static void record(unsigned op, int64_t a, int64_t b, int64_t c, int64_t d)
{
	struct rv_log *log = current_run->log;
	if (log->count < RV_LOG_MAX) {
		struct rv_entry *e = &log->entries[log->count];
		e->op = op;
		e->v[0] = a;
		e->v[1] = b;
		e->v[2] = c;
		e->v[3] = d;
	}
	log->count++;
}

/* FNV-1a over the bytes. */
static int64_t digest(const void *data, size_t size)
{
	const uint8_t *bytes = data;
	uint64_t h = 0xcbf29ce484222325ULL;
	for (size_t i = 0; i < size; i++) {
		h ^= bytes[i];
		h *= 0x100000001b3ULL;
	}
	return (int64_t)h;
}

static int64_t text_digest(const char *text)
{
	return text ? digest(text, strlen(text)) : -1;
}

/* Which encoder: 0 the run's, 1 + i paired encoder i, -1 another. */
static int64_t which_encoder(const struct obs_encoder *e)
{
	if (e == current_run->encoder)
		return 0;
	for (int i = 0; i < RV_PAIRED_MAX; i++)
		if (e && e == current_run->paired[i])
			return 1 + i;
	return -1;
}

/* Which flag: 1 the encoder's first_received, 2 its start_ts_set, 10 + i
 * paired encoder i's first_received, -1 another. */
static int64_t which_flag(const volatile bool *flag)
{
	struct rv_run *run = current_run;
	if (flag == &run->encoder->first_received)
		return 1;
	if (flag == &run->encoder->start_ts_set)
		return 2;
	for (int i = 0; i < RV_PAIRED_MAX; i++)
		if (flag == &run->paired[i]->first_received)
			return 10 + i;
	return -1;
}

static void rv_profile_start(const char *name)
{
	record(OP_PROFILE_START, text_digest(name), 0, 0, 0);
}

static void rv_profile_end(const char *name)
{
	record(OP_PROFILE_END, text_digest(name), 0, 0, 0);
}

static int rv_lock(pthread_mutex_t *mutex)
{
	record(OP_LOCK, mutex == &current_run->group->mutex, 0, 0, 0);
	return 0;
}

static int rv_unlock(pthread_mutex_t *mutex)
{
	record(OP_UNLOCK, mutex == &current_run->group->mutex, 0, 0, 0);
	return 0;
}

static bool rv_load_bool(const volatile bool *flag)
{
	bool value = *flag;
	record(OP_LOAD, which_flag(flag), value, 0, 0);
	return value;
}

static bool rv_set_bool(volatile bool *flag, bool value)
{
	bool old = *flag;
	record(OP_STORE, which_flag(flag), value, (int64_t)current_run->encoder->start_ts, 0);
	*flag = value;
	return old;
}

static obs_encoder_t *rv_get_encoder(obs_weak_encoder_t *weak)
{
	struct rv_run *run = current_run;
	for (int i = 0; i < RV_PAIRED_MAX; i++) {
		if (weak == &run->weak[i]) {
			bool alive = (run->script->alive >> i) & 1;
			record(OP_GET, i, alive, 0, 0);
			if (!alive)
				return NULL;
			run->held++;
			return run->paired[i];
		}
	}
	record(OP_GET, -1, 0, 0, 0);
	return NULL;
}

static void rv_release(obs_encoder_t *encoder)
{
	current_run->held--;
	record(OP_RELEASE, which_encoder(encoder), 0, 0, 0);
}

static bool rv_pause_check(struct pause_data *pause, uint64_t timestamp)
{
	record(OP_PAUSE, pause == &current_run->encoder->pause, (int64_t)timestamp, 0, 0);
	return current_run->script->pause != 0;
}

static void rv_reconfigure(obs_encoder_t *encoder)
{
	record(OP_RECONFIGURE, which_encoder(encoder), (int64_t)current_run->encoder->start_ts, 0, 0);
}

/* The encode frame field by field: the planes as whether each is the
 * frame's. */
static int64_t enc_frame_digest(const struct encoder_frame *f)
{
	const struct video_data *frame = current_run->frame;
	int64_t fields[2 * MAX_AV_PLANES + 2];
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		fields[i] = f->data[i] == frame->data[i] ? 1 : 0;
		fields[MAX_AV_PLANES + i] = f->linesize[i];
	}
	fields[2 * MAX_AV_PLANES] = f->frames;
	fields[2 * MAX_AV_PLANES + 1] = f->pts;
	return digest(fields, sizeof(fields));
}

static bool rv_do_encode(struct obs_encoder *encoder, struct encoder_frame *frame, const uint64_t *frame_cts)
{
	struct rv_run *run = current_run;
	record(OP_ENCODE,
	       which_encoder(encoder) | (int64_t)(frame_cts == &run->frame->timestamp) << 8 |
		       (int64_t)(frame_cts ? *frame_cts == run->frame->timestamp : 0) << 9,
	       enc_frame_digest(frame), (int64_t)encoder->start_ts, (int64_t)encoder->start_ts_set);
	return run->script->success != 0;
}

/* The original and the adapter, their calls the stand-ins. */
#define profile_start rv_profile_start
#define profile_end rv_profile_end
/* windows-gnu builds the oracle with -Dpthread_*=oracle_pthread_*. */
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock rv_lock
#define pthread_mutex_unlock rv_unlock
#define os_atomic_load_bool rv_load_bool
#define os_atomic_set_bool rv_set_bool
#define obs_weak_encoder_get_encoder rv_get_encoder
#define obs_encoder_release rv_release
#define video_pause_check rv_pause_check
#define handle_encoder_group_reconfigure_request rv_reconfigure
#define do_encode rv_do_encode
#define obs_encoder_audio_start_group_ready oracle_obs_encoder_audio_start_group_ready
#define obs_encoder_audio_start_paired_late oracle_obs_encoder_audio_start_paired_late
#define obs_encoder_audio_start_video_pts oracle_obs_encoder_audio_start_video_pts

bool oracle_obs_encoder_audio_start_group_ready(uint64_t group_start, uint64_t timestamp);
bool oracle_obs_encoder_audio_start_paired_late(uint64_t first_raw_ts, uint64_t timestamp);
int64_t oracle_obs_encoder_audio_start_video_pts(int64_t cur_pts, uint32_t timebase_num, uint32_t frame_rate_divisor);

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-receive-video-fields.c.h"

void oracle_receive_video(void *param, struct video_data *frame);
#define receive_video oracle_receive_video
#include "libobs/obs-encoder-receive-video.c.h"
#undef receive_video

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_group_wait;
	bool group_wait_when_started;
	bool keep_lock_on_wait;
	bool gone_paired_waits;
	bool no_release_on_wait;
	bool no_late_check;
	bool walk_when_received;
	bool no_pause_check;
	bool reconfigure_after_start;
	bool start_ts_always;
	bool no_start_ts_set;
	bool step_on_failure;
	bool cts_copy;
};

static RV_TLS const struct mutant_shape *current_shape;

static void mutant_receive_video(void *param, struct video_data *frame)
{
	const struct mutant_shape *m = current_shape;
	profile_start(receive_video_name);

	struct obs_encoder *encoder = param;
	struct encoder_frame enc_frame;
	uint64_t cts_copy = frame->timestamp;

	if (!m->no_group_wait && encoder->encoder_group && (m->group_wait_when_started || !encoder->start_ts)) {
		struct obs_encoder_group *group = encoder->encoder_group;
		bool ready = false;
		pthread_mutex_lock(&group->mutex);
		ready = obs_encoder_audio_start_group_ready(group->start_timestamp, frame->timestamp);
		if (!(m->keep_lock_on_wait && !ready))
			pthread_mutex_unlock(&group->mutex);
		if (!ready)
			goto wait_for_audio;
	}

	if ((m->walk_when_received || !os_atomic_load_bool(&encoder->first_received)) && encoder->paired_encoders.num) {
		for (size_t i = 0; i < encoder->paired_encoders.num; i++) {
			obs_encoder_t *paired = obs_weak_encoder_get_encoder(encoder->paired_encoders.array[i]);
			if (!paired) {
				if (m->gone_paired_waits)
					goto wait_for_audio;
				continue;
			}

			if (!os_atomic_load_bool(&paired->first_received) ||
			    (!m->no_late_check &&
			     obs_encoder_audio_start_paired_late(paired->first_raw_ts, frame->timestamp))) {
				if (!m->no_release_on_wait)
					obs_encoder_release(paired);
				goto wait_for_audio;
			}

			obs_encoder_release(paired);
		}
	}

	if (!m->no_pause_check && video_pause_check(&encoder->pause, frame->timestamp))
		goto wait_for_audio;

	if (!m->reconfigure_after_start)
		handle_encoder_group_reconfigure_request(encoder);

	memset(&enc_frame, 0, sizeof(struct encoder_frame));

	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		enc_frame.data[i] = frame->data[i];
		enc_frame.linesize[i] = frame->linesize[i];
	}

	if (m->start_ts_always || !encoder->start_ts) {
		encoder->start_ts = frame->timestamp;
		if (!m->no_start_ts_set)
			os_atomic_set_bool(&encoder->start_ts_set, true);
	}

	if (m->reconfigure_after_start)
		handle_encoder_group_reconfigure_request(encoder);

	enc_frame.frames = 1;
	enc_frame.pts = encoder->cur_pts;

	if (do_encode(encoder, &enc_frame, m->cts_copy ? &cts_copy : &frame->timestamp) || m->step_on_failure)
		encoder->cur_pts = obs_encoder_audio_start_video_pts(encoder->cur_pts, encoder->timebase_num,
								     encoder->frame_rate_divisor);

wait_for_audio:
	profile_end(receive_video_name);
}

#undef obs_encoder_audio_start_video_pts
#undef obs_encoder_audio_start_paired_late
#undef obs_encoder_audio_start_group_ready
#undef do_encode
#undef handle_encoder_group_reconfigure_request
#undef video_pause_check
#undef obs_encoder_release
#undef obs_weak_encoder_get_encoder
#undef os_atomic_set_bool
#undef os_atomic_load_bool
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#undef profile_end
#undef profile_start

#define RV_MUTANTS 13

static const struct mutant_shape shapes[RV_MUTANTS] = {
	{.no_group_wait = true},      {.group_wait_when_started = true}, {.keep_lock_on_wait = true},
	{.gone_paired_waits = true},  {.no_release_on_wait = true},      {.no_late_check = true},
	{.walk_when_received = true}, {.no_pause_check = true},          {.reconfigure_after_start = true},
	{.start_ts_always = true},    {.no_start_ts_set = true},         {.step_on_failure = true},
	{.cts_copy = true},
};

typedef void (*receive_video_fn)(void *param, struct video_data *frame);

static uint8_t rv_planes[3][16];

/* The Rust owner of a group's members locks through the same recorder. */
static const struct oracle_encoder_group_hooks group_hooks = {rv_lock, rv_unlock};

static void run_script(struct rv_log *log, receive_video_fn fn, const struct rv_script *s)
{
	struct rv_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->encoder = calloc(1, sizeof(struct obs_encoder));
	run->group = calloc(1, sizeof(struct obs_encoder_group));
	run->frame = calloc(1, sizeof(struct video_data));
	if (!run->encoder || !run->group || !run->frame)
		abort();
	for (int i = 0; i < RV_PAIRED_MAX; i++) {
		run->paired[i] = calloc(1, sizeof(struct obs_encoder));
		if (!run->paired[i])
			abort();
		run->paired[i]->first_received = (s->paired_received >> i) & 1;
		run->paired[i]->first_raw_ts = s->first_raw_ts[i];
	}

	struct obs_encoder *e = run->encoder;
	run->group->start_timestamp = s->group_start;
	e->encoder_group = s->has_group ? run->group : NULL;
	e->start_ts = s->start_ts;
	e->start_ts_set = s->start_ts != 0;
	e->first_received = s->first_received != 0;
	e->cur_pts = s->cur_pts;
	e->timebase_num = s->timebase_num;
	e->frame_rate_divisor = s->divisor;
	da_init(e->paired_encoders);
	unsigned paired = s->paired_num < RV_PAIRED_MAX ? s->paired_num : RV_PAIRED_MAX;
	for (unsigned i = 0; i < paired; i++) {
		struct obs_weak_encoder *weak = &run->weak[i];
		da_push_back(e->paired_encoders, &weak);
	}

	struct video_data *frame = run->frame;
	for (int i = 0; i < 3; i++) {
		frame->data[i] = rv_planes[i];
		frame->linesize[i] = 16u * (uint32_t)(i + 1);
	}
	frame->timestamp = s->timestamp;

	current_run = run;
	oracle_encoder_group_set(&group_hooks);
	fn(e, frame);

	record(OP_RESULT, (int64_t)e->start_ts, e->start_ts_set, e->cur_pts, run->held);
	oracle_encoder_group_set(NULL);
	current_run = NULL;

	da_free(e->paired_encoders);
	for (int i = 0; i < RV_PAIRED_MAX; i++)
		free(run->paired[i]);
	free(run->frame);
	free(run->group);
	free(run->encoder);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct rv_log *x, const struct rv_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < RV_LOG_MAX ? x->count : RV_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct rv_entry *a = &x->entries[i];
		const struct rv_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 4; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(receive_video_fn expected, receive_video_fn actual, const struct rv_script *s)
{
	struct rv_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > RV_LOG_MAX || logs[1].count > RV_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_receive_video_probe(receive_video_fn actual, const struct rv_script *script);
unsigned oracle_encoder_receive_video_mutants(void);
unsigned oracle_encoder_receive_video_mutant_probe(unsigned index, const struct rv_script *script);
size_t oracle_encoder_receive_video_script_size(void);
size_t oracle_encoder_receive_video_frame_size(void);
unsigned oracle_encoder_receive_video_log(receive_video_fn fn, const struct rv_script *script,
					  int64_t out[RV_LOG_MAX][5]);

size_t oracle_encoder_receive_video_script_size(void)
{
	return sizeof(struct rv_script);
}

size_t oracle_encoder_receive_video_frame_size(void)
{
	return sizeof(struct encoder_frame);
}

/* The original against the Rust export. */
unsigned oracle_encoder_receive_video_probe(receive_video_fn actual, const struct rv_script *script)
{
	return compare(oracle_receive_video, actual, script);
}

/* One run's log (op, then its four values), for the Rust test to read; the
 * entry count. fn NULL runs the original. */
unsigned oracle_encoder_receive_video_log(receive_video_fn fn, const struct rv_script *script,
					  int64_t out[RV_LOG_MAX][5])
{
	struct rv_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, fn ? fn : oracle_receive_video, script);
	unsigned count = log->count < RV_LOG_MAX ? log->count : RV_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 4; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

unsigned oracle_encoder_receive_video_mutants(void)
{
	return RV_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_encoder_receive_video_mutant_probe(unsigned index, const struct rv_script *script)
{
	if (index >= RV_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_receive_video, mutant_receive_video, script);
	current_shape = NULL;
	return result;
}
