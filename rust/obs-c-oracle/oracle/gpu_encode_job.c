/* Tier 3 (#7706): the original obs_gpu_encode_run_job() and obs_gpu_encode_send_off() of
 * libobs/obs-gpu-encode-job.c.h, renamed oracle_*, against the Rust exports.
 *
 * Both run one job over the same real-layout encoder, texture frame, packet and job
 * state. The exports reach them through the production adapter
 * (libobs/obs-gpu-encode-job-fields.c.h, compiled here under its own names) and the
 * owners of the pts, the packet times and the timebase. Recording stand-ins take the
 * place of the clock (each read a later time), the profiler, both texture encodes (with
 * every argument), the graphics lock, the keyed mutex (with the key), the sync and
 * send_off_encoder_packet(), each with the encoder's pts and number of packet times at
 * that moment. After the call the log gets the job state, the pts and the last packet
 * time. Planted mutants of the original run through the same probe. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define GJ_TLS __declspec(thread)
#else
#define GJ_TLS _Thread_local
#endif

#define GJ_LOG_MAX 32

enum gj_op {
	OP_NOW = 1,
	OP_PROFILE_START,
	OP_PROFILE_END,
	OP_TIMED_START,
	OP_TIMED_END,
	OP_ENCODE,
	OP_ENCODE2,
	OP_KEYS,
	OP_GRAPHICS,
	OP_ACQUIRE,
	OP_RELEASE,
	OP_WAIT,
	OP_DONE,
	OP_SEND,
	OP_STATE,
	OP_ENCODER,
	OP_TIME,
};

/* One job as the Rust test scripts it. */
struct gj_script {
	uint64_t timestamp;
	uint64_t lock_key;
	uint64_t expected_next_key;
	/* The key the plugin hands on, when writes_key is set. */
	uint64_t next_key;
	int64_t cur_pts;
	uint32_t timebase_num;
	uint32_t divisor;
	uint32_t job_index;
	uint8_t writes_key;
	uint8_t success;
	uint8_t received;
	uint8_t texture2;
	uint8_t synced;
	uint8_t has_successor;
	uint8_t shares;
	uint8_t shares_non_interleaved;
	/* Only obs_gpu_encode_send_off(). */
	uint8_t send_off_only;
	uint8_t pad[3];
};

struct gj_entry {
	unsigned op;
	int64_t v[4];
};

struct gj_log {
	unsigned count;
	struct gj_entry entries[GJ_LOG_MAX];
};

struct gj_run {
	struct gj_log *log;
	const struct gj_script *script;
	struct obs_encoder *encoder;
	struct obs_tex_frame tf;
	struct encoder_packet pkt;
	uint64_t clock;
};

static GJ_TLS struct gj_run *current_run;

static void record(unsigned op, int64_t a, int64_t b)
{
	struct gj_log *log = current_run->log;
	const struct obs_encoder *e = current_run->encoder;
	if (log->count < GJ_LOG_MAX) {
		struct gj_entry *entry = &log->entries[log->count];
		entry->op = op;
		entry->v[0] = a;
		entry->v[1] = b;
		entry->v[2] = e->cur_pts;
		/* The original appends the entry before it reads the clock for it, the
		 * export after: nobody sees the entry in between. */
		entry->v[3] = op == OP_NOW ? 0 : (int64_t)e->encoder_packet_times.num;
	}
	log->count++;
}

static uint64_t gj_gettime(void)
{
	current_run->clock += 1000;
	record(OP_NOW, (int64_t)current_run->clock, 0);
	return current_run->clock;
}

static void gj_profile_start(const char *name)
{
	record(OP_PROFILE_START, strcmp(name, "gpu_encode_frame") == 0, 0);
}

static void gj_profile_end(const char *name)
{
	record(OP_PROFILE_END, strcmp(name, "gpu_encode_frame") == 0, 0);
}

static uint64_t gj_timed_start(void)
{
	record(OP_TIMED_START, 0, 0);
	return 77;
}

static void gj_timed_end(struct obs_encoder *encoder, uint64_t start)
{
	record(OP_TIMED_END, encoder == current_run->encoder, (int64_t)start);
}

static bool encoded(void *data, int64_t pts, uint64_t lock_key, uint64_t *next_key, struct encoder_packet *packet,
		    bool *received)
{
	const struct gj_script *s = current_run->script;
	record(OP_KEYS, (int64_t)lock_key, (int64_t)*next_key);
	record(OP_KEYS, pts, (data == current_run) | (packet == &current_run->pkt) << 1 | (*received) << 2);
	if (s->writes_key)
		*next_key = s->next_key;
	if (s->received)
		*received = true;
	return s->success != 0;
}

static bool gj_encode(void *data, uint32_t handle, int64_t pts, uint64_t lock_key, uint64_t *next_key,
		      struct encoder_packet *packet, bool *received)
{
	record(OP_ENCODE, handle, 0);
	return encoded(data, pts, lock_key, next_key, packet, received);
}

static bool gj_encode2(void *data, struct encoder_texture *texture, int64_t pts, uint64_t lock_key, uint64_t *next_key,
		       struct encoder_packet *packet, bool *received)
{
	const struct obs_tex_frame *tf = &current_run->tf;
	record(OP_ENCODE2, texture->handle,
	       (texture->tex[0] == tf->tex) | (texture->tex[1] == tf->tex_uv) << 1 | (texture->tex[2] == NULL) << 2);
	return encoded(data, pts, lock_key, next_key, packet, received);
}

static void gj_enter(void)
{
	record(OP_GRAPHICS, 1, 0);
}

static void gj_leave(void)
{
	record(OP_GRAPHICS, 0, 0);
}

static void gj_acquire(struct obs_tex_frame *tf)
{
	record(OP_ACQUIRE, (int64_t)tf->lock_key,
	       (tf->handle == current_run->tf.handle) | (tf != &current_run->tf) << 1);
}

static void gj_release(struct obs_tex_frame *tf)
{
	record(OP_RELEASE, (int64_t)tf->lock_key, tf->handle == current_run->tf.handle);
}

/* The sync is only a token here. */
static struct gpu_encode_sync *token(void)
{
	return (struct gpu_encode_sync *)current_run;
}

static void gj_wait(struct gpu_encode_sync *sync, size_t job_index)
{
	record(OP_WAIT, sync == token(), (int64_t)job_index);
}

static void gj_done(struct gpu_encode_sync *sync, size_t job_index)
{
	record(OP_DONE, sync == token(), (int64_t)job_index);
}

static void gj_send(obs_encoder_t *encoder, bool success, bool received, struct encoder_packet *pkt)
{
	record(OP_SEND, success | received << 1, (encoder == current_run->encoder) | (pkt == &current_run->pkt) << 1);
}

/* The original and the adapter, their calls the stand-ins. */
#define os_gettime_ns gj_gettime
#define profile_start gj_profile_start
#define profile_end gj_profile_end
#define obs_encoder_profiler_begin gj_timed_start
#define obs_encoder_profiler_end gj_timed_end
#define obs_enter_graphics gj_enter
#define obs_leave_graphics gj_leave
#define obs_host_tex_frame_acquire gj_acquire
#define obs_host_tex_frame_release gj_release
#define obs_gpu_encode_sync_wait_predecessor gj_wait
#define obs_gpu_encode_sync_done gj_done
#define send_off_encoder_packet gj_send
#define obs_encoder_audio_start_video_pts oracle_obs_encoder_audio_start_video_pts
#define obs_encoder_gpu_gates_record_timing oracle_obs_encoder_gpu_gates_record_timing

int64_t oracle_obs_encoder_audio_start_video_pts(int64_t cur_pts, uint32_t timebase_num, uint32_t frame_rate_divisor);
bool oracle_obs_encoder_gpu_gates_record_timing(uint64_t frame_ts);

/* The production adapter the Rust exports call, under its real names. */
#include "libobs/obs-gpu-encode-job-fields.c.h"

#define obs_gpu_encode_run_job oracle_obs_gpu_encode_run_job
#define obs_gpu_encode_send_off oracle_obs_gpu_encode_send_off
void obs_gpu_encode_run_job(obs_encoder_t *encoder, const struct obs_tex_frame *tf, struct encoder_packet *pkt,
			    struct gpu_encode_job_state *state, struct gpu_encode_sync *sync, size_t job_index);
void obs_gpu_encode_send_off(obs_encoder_t *encoder, struct encoder_packet *pkt,
			     const struct gpu_encode_job_state *state);
#include "libobs/obs-gpu-encode-job.c.h"
#undef obs_gpu_encode_send_off
#undef obs_gpu_encode_run_job

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool fer_after_encode;
	bool discarded_recorded;
	bool zero_ts_recorded;
	bool ferc_on_failure;
	bool advance_without_successor;
	bool advance_always;
	bool no_wait;
	bool no_done;
	bool keep_returned_key;
	bool unsynced_advance;
	bool never_defer;
	bool defer_on_shared;
	bool no_defer_on_failure;
	bool defer_keeps_done;
	bool step_before_send;
	bool no_step_on_failure;
	bool no_divisor;
	bool texture2_ignored;
};

static GJ_TLS const struct mutant_shape *current_shape;

static void mutant_send_off(obs_encoder_t *encoder, struct encoder_packet *pkt,
			    const struct gpu_encode_job_state *state)
{
	const struct mutant_shape *m = current_shape;
	const int64_t next = obs_encoder_audio_start_video_pts(encoder->cur_pts, encoder->timebase_num,
							       m->no_divisor ? 1 : encoder->frame_rate_divisor);
	if (m->step_before_send)
		encoder->cur_pts = next;
	send_off_encoder_packet(encoder, state->success, state->received, pkt);
	if (!(m->no_step_on_failure && !state->success))
		encoder->cur_pts = next;
}

static void mutant_run_job(obs_encoder_t *encoder, const struct obs_tex_frame *tf, struct encoder_packet *pkt,
			   struct gpu_encode_job_state *state, struct gpu_encode_sync *sync, size_t job_index)
{
	const struct mutant_shape *m = current_shape;
	uint64_t next_key = state->expected_next_key;
	bool received = false;
	bool success = false;

	/* Get the frame encode request timestamp. This
	 * needs to be read just before the encode request.
	 */
	uint64_t fer_ts = os_gettime_ns();

	profile_start(gpu_encode_frame_name);
	const uint64_t profiler_start = obs_encoder_profiler_begin();
	if (encoder->info.encode_texture2 && !m->texture2_ignored) {
		struct encoder_texture tex = {0};

		tex.handle = tf->handle;
		tex.tex[0] = tf->tex;
		tex.tex[1] = tf->tex_uv;
		tex.tex[2] = NULL;
		success = encoder->info.encode_texture2(encoder->context.data, &tex, encoder->cur_pts, state->lock_key,
							&next_key, pkt, &received);
	} else {
		success = encoder->info.encode_texture(encoder->context.data, tf->handle, encoder->cur_pts,
						       state->lock_key, &next_key, pkt, &received);
	}
	obs_encoder_profiler_end(encoder, profiler_start);
	profile_end(gpu_encode_frame_name);
	if (m->fer_after_encode)
		fer_ts = os_gettime_ns();

	/* Read before the key is advanced below. A packet received by the same
	 * call is an older frame's. */
	const bool discarded = success && next_key == state->lock_key;

	/* On keyed-mutex hosts (shared handle valid, sync given), if an encoder
	 * returns without advancing the keyed mutex while a downstream encoder
	 * waits on expected_next_key (= lock_key + 1), wait for predecessors to
	 * finish their encode calls and advance the keyed mutex so downstream
	 * encoders cannot deadlock. */
	if (m->unsynced_advance && !sync && next_key != state->expected_next_key && state->has_successor)
		next_key = state->expected_next_key;
	if (sync) {
		if (m->advance_always ||
		    (next_key != state->expected_next_key && (m->advance_without_successor || state->has_successor))) {
			if (!m->no_wait)
				obs_gpu_encode_sync_wait_predecessor(sync, job_index);

			struct obs_tex_frame advance = *tf;
			advance.lock_key = state->lock_key;
			obs_enter_graphics();
			obs_host_tex_frame_acquire(&advance);
			obs_host_tex_frame_release(&advance);
			obs_leave_graphics();
			if (!m->keep_returned_key)
				next_key = state->expected_next_key;
		}

		if (!m->no_done)
			obs_gpu_encode_sync_done(sync, job_index);
	}

	state->actual_next_key = next_key;
	state->success = success;
	state->received = received;

	/* Generate and enqueue the frame timing metrics, namely
	 * the CTS (composition time), FER (frame encode request), FERC
	 * (frame encode request complete) and current PTS. PTS is used to
	 * associate the frame timing data with the encode packet. A discarded
	 * input never gets a packet, so its entry would never be removed. */
	if ((m->discarded_recorded || !discarded) &&
	    (m->zero_ts_recorded || obs_encoder_gpu_gates_record_timing(tf->timestamp))) {
		struct encoder_packet_time *ept = da_push_back_new(encoder->encoder_packet_times);
		// Get the frame encode request complete timestamp
		if (success || m->ferc_on_failure) {
			ept->ferc = os_gettime_ns();
		} else {
			// Encode had error, set ferc to 0
			ept->ferc = 0;
		}

		ept->pts = encoder->cur_pts;
		ept->cts = tf->timestamp;
		ept->fer = fer_ts;
	}

	/* Disjoint outputs and successful interleaved AV outputs deliver in
	 * parallel. Shared non-interleaved outputs (default_encoded_callback
	 * has no mutex) and failures on a shared output (full_stop writes
	 * output->stop_code) run sequentially on gpu_encode_thread after join. */
	bool defer_send_off = state->shares_non_interleaved_output || (!success && state->shares_output);
	if (m->never_defer)
		defer_send_off = false;
	if (m->defer_on_shared)
		defer_send_off = state->shares_output || state->shares_non_interleaved_output;
	if (m->no_defer_on_failure)
		defer_send_off = state->shares_non_interleaved_output;
	if (m->defer_keeps_done && defer_send_off)
		state->send_off_done = true;
	if (!defer_send_off) {
		mutant_send_off(encoder, pkt, state);
		state->send_off_done = true;
	}
}

#define GJ_MUTANTS 18

static const struct mutant_shape shapes[GJ_MUTANTS] = {
	{.fer_after_encode = true},
	{.discarded_recorded = true},
	{.zero_ts_recorded = true},
	{.ferc_on_failure = true},
	{.advance_without_successor = true},
	{.advance_always = true},
	{.no_wait = true},
	{.no_done = true},
	{.keep_returned_key = true},
	{.unsynced_advance = true},
	{.never_defer = true},
	{.defer_on_shared = true},
	{.no_defer_on_failure = true},
	{.defer_keeps_done = true},
	{.step_before_send = true},
	{.no_step_on_failure = true},
	{.no_divisor = true},
	{.texture2_ignored = true},
};

typedef void (*run_job_fn)(obs_encoder_t *encoder, const struct obs_tex_frame *tf, struct encoder_packet *pkt,
			   struct gpu_encode_job_state *state, struct gpu_encode_sync *sync, size_t job_index);
typedef void (*send_off_fn)(obs_encoder_t *encoder, struct encoder_packet *pkt,
			    const struct gpu_encode_job_state *state);

static uint8_t textures[2];

static void run_script(struct gj_log *log, run_job_fn run_job, send_off_fn send_off, const struct gj_script *s)
{
	struct gj_run *run = calloc(1, sizeof(*run));
	struct obs_encoder *e = calloc(1, sizeof(*e));
	if (!run || !e)
		abort();
	run->log = log;
	run->script = s;
	run->encoder = e;
	run->clock = 5000;
	/* Only compared, never used. */
	run->tf.tex = (gs_texture_t *)&textures[0];
	run->tf.tex_uv = (gs_texture_t *)&textures[1];
	run->tf.handle = 41;
	run->tf.timestamp = s->timestamp;
	run->tf.lock_key = 99;
	e->context.data = run;
	e->info.encode_texture = gj_encode;
	e->info.encode_texture2 = s->texture2 ? gj_encode2 : NULL;
	e->cur_pts = s->cur_pts;
	e->timebase_num = s->timebase_num;
	e->frame_rate_divisor = s->divisor;

	struct gpu_encode_job_state state = {
		.lock_key = s->lock_key,
		.expected_next_key = s->expected_next_key,
		.actual_next_key = s->expected_next_key,
		.has_successor = s->has_successor != 0,
		.shares_output = s->shares != 0,
		.shares_non_interleaved_output = s->shares_non_interleaved != 0,
	};

	current_run = run;
	if (s->send_off_only) {
		state.success = s->success != 0;
		state.received = s->received != 0;
		send_off(e, &run->pkt, &state);
	} else {
		run_job(e, &run->tf, &run->pkt, &state, s->synced ? token() : NULL, s->job_index);
	}
	record(OP_STATE, (int64_t)state.actual_next_key,
	       state.success | state.received << 1 | state.send_off_done << 2 | state.has_successor << 3 |
		       state.shares_output << 4 | state.shares_non_interleaved_output << 5);
	record(OP_STATE, (int64_t)state.lock_key, (int64_t)state.expected_next_key);
	record(OP_ENCODER, (int64_t)run->tf.lock_key, 0);
	if (e->encoder_packet_times.num) {
		const struct encoder_packet_time *time = da_end(e->encoder_packet_times);
		record(OP_TIME, time->pts, (int64_t)time->cts);
		record(OP_TIME, (int64_t)time->fer, (int64_t)time->ferc);
		record(OP_TIME, (int64_t)time->pir, 0);
	}
	current_run = NULL;

	da_free(e->encoder_packet_times);
	free(e);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct gj_log *x, const struct gj_log *y)
{
	if (x->count != y->count)
		return false;
	for (unsigned i = 0; i < x->count && i < GJ_LOG_MAX; i++) {
		if (x->entries[i].op != y->entries[i].op)
			return false;
		for (unsigned k = 0; k < 4; k++)
			if (x->entries[i].v[k] != y->entries[i].v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(run_job_fn run_job, send_off_fn send_off, const struct gj_script *s)
{
	struct gj_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], oracle_obs_gpu_encode_run_job, oracle_obs_gpu_encode_send_off, s);
	run_script(&logs[1], run_job, send_off, s);
	unsigned result = (logs[0].count > GJ_LOG_MAX || logs[1].count > GJ_LOG_MAX) ? 2 : 0;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

size_t oracle_gpu_encode_job_script_size(void);
unsigned oracle_gpu_encode_job_probe(run_job_fn run_job, send_off_fn send_off, const struct gj_script *script);
unsigned oracle_gpu_encode_job_ops(run_job_fn run_job, send_off_fn send_off, const struct gj_script *script,
				   unsigned out[GJ_LOG_MAX]);
unsigned oracle_gpu_encode_job_mutants(void);
unsigned oracle_gpu_encode_job_mutant_probe(unsigned index, const struct gj_script *script);

size_t oracle_gpu_encode_job_script_size(void)
{
	return sizeof(struct gj_script);
}

/* The originals against the Rust exports. */
unsigned oracle_gpu_encode_job_probe(run_job_fn run_job, send_off_fn send_off, const struct gj_script *script)
{
	return compare(run_job, send_off, script);
}

/* What one run logged, in order, for the Rust test to read; the count. */
unsigned oracle_gpu_encode_job_ops(run_job_fn run_job, send_off_fn send_off, const struct gj_script *script,
				   unsigned out[GJ_LOG_MAX])
{
	struct gj_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, run_job, send_off, script);
	const unsigned count = log->count;
	for (unsigned i = 0; i < count && i < GJ_LOG_MAX; i++)
		out[i] = log->entries[i].op;
	free(log);
	return count;
}

unsigned oracle_gpu_encode_job_mutants(void)
{
	return GJ_MUTANTS;
}

/* The originals against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_gpu_encode_job_mutant_probe(unsigned index, const struct gj_script *script)
{
	if (index >= GJ_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(mutant_run_job, mutant_send_off, script);
	current_shape = NULL;
	return result;
}
