/* Tier 3 (#6696): the unchanged receive_audio() of
 * libobs/obs-encoder-receive-audio.c.h (with its static helpers), renamed
 * oracle_receive_audio(), against the Rust export.
 *
 * Both run over the same real-layout objects: a struct obs_encoder with its
 * planes, sample rate, block and frame sizes, first_received,
 * first_raw_ts, start_ts, cur_pts, real input deques (some audio already
 * buffered, or none), output buffers and at most one paired encoder behind
 * a weak reference (gone or alive, with its start_ts_set and start_ts), and
 * a struct audio_data packet with patterned planes. The export reaches them
 * through the production adapter
 * (libobs/obs-encoder-receive-audio-fields.c.h, compiled here under its own
 * names, the one definition of each adapter in the oracle library). The
 * deques, bfree() and the audio start decisions are the C originals
 * (oracle/encoder_audio_start.c, oracle/encoder_audio_start_frames.c).
 * Recording stand-ins take the place of profile_start() and profile_end()
 * (the name's text), os_atomic_load_bool() and os_atomic_set_bool() (which
 * flag), obs_weak_encoder_get_encoder() and obs_encoder_release() (which
 * encoder), audio_pause_check() (which record, whether it got the call's
 * copy, the copy's frames and timestamp, the rate and sample size; it can
 * drop the packet or cut frames off its front) and do_encode() (the encode
 * frame field by field with the bytes of each plane, the timestamp
 * pointer, start_ts and cur_pts then). After the call the log gets the
 * encoder's start_ts, first_raw_ts, first_received, cur_pts, the
 * references still held, and each input deque's size, capacity and bytes.
 * Planted mutants of the original run through the same probe.
 *
 * Intentional difference (#7094): the Rust loads the paired encoder's
 * start_ts_set again after it reads its start_ts, and uses the time only if
 * the flag is still set. The fixed copy (the mutant body with
 * recheck_start_ts_set) must match the Rust on every script, and differs
 * from the original exactly where that second load happens. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>
#include <string.h>

#if defined(_MSC_VER)
#define RA_TLS __declspec(thread)
#else
#define RA_TLS _Thread_local
#endif

#define RA_LOG_MAX 96
#define RA_PLANES_MAX 3
#define RA_SLACK 64

enum ra_op {
	OP_PROFILE_START = 1,
	OP_PROFILE_END,
	OP_LOAD,
	OP_STORE,
	OP_GET,
	OP_RELEASE,
	OP_PAUSE,
	OP_ENCODE,
	OP_RESULT,
	OP_DEQUE,
};

/* One call as the Rust test scripts it. */
struct ra_script {
	uint64_t timestamp;
	uint64_t start_ts;
	uint64_t first_raw_ts;
	uint64_t paired_start_ts;
	int64_t cur_pts;
	uint32_t frames;
	uint32_t samplerate;
	uint32_t framesize;
	/* Frames already in each input deque. */
	uint32_t buffered;
	/* Frames the pause check cuts off the front (pause 2). */
	uint32_t pause_cut;
	/* Encode number (1-based) that fails; 0 none. */
	uint32_t fail_at;
	uint8_t planes;
	uint8_t first_received;
	/* 0 no paired encoder, 1 gone, 2 alive. */
	uint8_t paired;
	uint8_t paired_start_ts_set;
	/* 0 pass, 1 drop, 2 cut. */
	uint8_t pause;
	uint8_t pad[3];
};

struct ra_entry {
	unsigned op;
	int64_t v[4];
};

struct ra_log {
	unsigned count;
	struct ra_entry entries[RA_LOG_MAX];
};

struct ra_run {
	struct ra_log *log;
	const struct ra_script *script;
	struct obs_encoder *encoder;
	struct obs_encoder *paired;
	struct obs_weak_encoder weak;
	struct audio_data *input;
	uint8_t *packet[RA_PLANES_MAX];
	unsigned encodes;
	int held;
};

static RA_TLS struct ra_run *current_run;

static void record(unsigned op, int64_t a, int64_t b, int64_t c, int64_t d)
{
	struct ra_log *log = current_run->log;
	if (log->count < RA_LOG_MAX) {
		struct ra_entry *e = &log->entries[log->count];
		e->op = op;
		e->v[0] = a;
		e->v[1] = b;
		e->v[2] = c;
		e->v[3] = d;
	}
	log->count++;
}

/* FNV-1a over the bytes. */
static uint64_t digest_more(uint64_t h, const void *data, size_t size)
{
	const uint8_t *bytes = data;
	for (size_t i = 0; i < size; i++) {
		h ^= bytes[i];
		h *= 0x100000001b3ULL;
	}
	return h;
}

static int64_t digest(const void *data, size_t size)
{
	return (int64_t)digest_more(0xcbf29ce484222325ULL, data, size);
}

static int64_t text_digest(const char *text)
{
	return text ? digest(text, strlen(text)) : -1;
}

/* Which encoder: 0 the run's, 1 the paired one, -1 NULL, -2 another. */
static int64_t which_encoder(const struct obs_encoder *e)
{
	if (!e)
		return -1;
	if (e == current_run->encoder)
		return 0;
	if (e == current_run->paired)
		return 1;
	return -2;
}

/* Which flag: 1 the encoder's first_received, 2 its start_ts_set, 11 the
 * paired encoder's first_received, 12 its start_ts_set, -1 another. */
static int64_t which_flag(const volatile bool *flag)
{
	struct ra_run *run = current_run;
	if (flag == &run->encoder->first_received)
		return 1;
	if (flag == &run->encoder->start_ts_set)
		return 2;
	if (flag == &run->paired->first_received)
		return 11;
	if (flag == &run->paired->start_ts_set)
		return 12;
	return -1;
}

static void ra_profile_start(const char *name)
{
	record(OP_PROFILE_START, text_digest(name), 0, 0, 0);
}

static void ra_profile_end(const char *name)
{
	record(OP_PROFILE_END, text_digest(name), 0, 0, 0);
}

static bool ra_load_bool(const volatile bool *flag)
{
	bool value = *flag;
	record(OP_LOAD, which_flag(flag), value, 0, 0);
	return value;
}

static bool ra_set_bool(volatile bool *flag, bool value)
{
	bool old = *flag;
	record(OP_STORE, which_flag(flag), value, (int64_t)current_run->encoder->first_raw_ts,
	       (int64_t)current_run->encoder->audio_input_buffer[0].size);
	*flag = value;
	return old;
}

static obs_encoder_t *ra_get_encoder(obs_weak_encoder_t *weak)
{
	struct ra_run *run = current_run;
	if (weak != &run->weak) {
		record(OP_GET, -1, 0, 0, 0);
		return NULL;
	}
	bool alive = run->script->paired == 2;
	record(OP_GET, 0, alive, 0, 0);
	if (!alive)
		return NULL;
	run->held++;
	return run->paired;
}

static void ra_release(obs_encoder_t *encoder)
{
	if (encoder)
		current_run->held--;
	record(OP_RELEASE, which_encoder(encoder), 0, 0, 0);
}

static bool ra_pause_check(struct pause_data *pause, struct audio_data *data, size_t sample_rate, size_t sample_size)
{
	struct ra_run *run = current_run;
	record(OP_PAUSE,
	       (pause == &run->encoder->pause) | (int64_t)(data != run->input) << 1 |
		       (int64_t)(data->data[0] == run->input->data[0]) << 2,
	       (int64_t)data->frames, (int64_t)data->timestamp, (int64_t)(sample_rate * 16 + sample_size));
	if (run->script->pause == 1)
		return true;
	if (run->script->pause == 2) {
		uint32_t cut = run->script->pause_cut < data->frames ? run->script->pause_cut : data->frames;
		for (size_t i = 0; i < MAX_AV_PLANES; i++)
			if (data->data[i])
				data->data[i] += cut * sample_size;
		data->frames -= cut;
		data->timestamp += audio_frames_to_ns(sample_rate, cut);
	}
	return false;
}

/* The encode frame field by field: each plane as whether it is the
 * encoder's output buffer, its line size and the bytes of a frame. */
static int64_t enc_frame_digest(const struct encoder_frame *f)
{
	const struct obs_encoder *e = current_run->encoder;
	uint64_t h = 0xcbf29ce484222325ULL;
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		int64_t fields[2] = {f->data[i] == e->audio_output_buffer[i] ? 1 : (f->data[i] ? 2 : 0),
				     f->linesize[i]};
		h = digest_more(h, fields, sizeof(fields));
		if (f->data[i] && f->data[i] == e->audio_output_buffer[i])
			h = digest_more(h, f->data[i], e->framesize_bytes);
	}
	int64_t tail[2] = {f->frames, f->pts};
	h = digest_more(h, tail, sizeof(tail));
	return (int64_t)h;
}

static bool ra_do_encode(struct obs_encoder *encoder, struct encoder_frame *frame, const uint64_t *frame_cts)
{
	struct ra_run *run = current_run;
	run->encodes++;
	record(OP_ENCODE, which_encoder(encoder) | (int64_t)(frame_cts != NULL) << 8, enc_frame_digest(frame),
	       (int64_t)encoder->start_ts, encoder->cur_pts);
	return run->encodes != run->script->fail_at;
}

/* The original and the adapter, their calls the stand-ins. */
#define profile_start ra_profile_start
#define profile_end ra_profile_end
#define os_atomic_load_bool ra_load_bool
#define os_atomic_set_bool ra_set_bool
#define obs_weak_encoder_get_encoder ra_get_encoder
#define obs_encoder_release ra_release
#define audio_pause_check ra_pause_check
#define do_encode ra_do_encode
#define obs_encoder_audio_start_size oracle_obs_encoder_audio_start_size
#define obs_encoder_audio_start_paired oracle_obs_encoder_audio_start_paired
#define obs_encoder_audio_start_unpaired oracle_obs_encoder_audio_start_unpaired
#define obs_encoder_audio_start_no_video oracle_obs_encoder_audio_start_no_video
#define obs_encoder_audio_start_packet oracle_obs_encoder_audio_start_packet
#define obs_encoder_audio_start_offset_ns oracle_obs_encoder_audio_start_offset_ns
#define obs_encoder_audio_start_offset_size oracle_obs_encoder_audio_start_offset_size
#define obs_encoder_audio_start_buffer_offset oracle_obs_encoder_audio_start_buffer_offset
#define obs_encoder_audio_start_push_size oracle_obs_encoder_audio_start_push_size
#define obs_encoder_audio_start_can_send oracle_obs_encoder_audio_start_can_send
#define obs_encoder_audio_start_audio_pts oracle_obs_encoder_audio_start_audio_pts
#define obs_encoder_audio_start_frames_offset oracle_obs_encoder_audio_start_frames_offset
#define obs_encoder_audio_start_frames_duration oracle_obs_encoder_audio_start_frames_duration

size_t oracle_obs_encoder_audio_start_size(uint32_t frames, size_t blocksize);
bool oracle_obs_encoder_audio_start_paired(uint64_t start_ts, bool has_paired);
bool oracle_obs_encoder_audio_start_unpaired(uint64_t start_ts, bool has_paired);
bool oracle_obs_encoder_audio_start_no_video(uint64_t v_start_ts);
struct obs_encoder_audio_start_plan oracle_obs_encoder_audio_start_packet(uint64_t timestamp, uint64_t duration_ns,
									  uint64_t v_start_ts);
uint64_t oracle_obs_encoder_audio_start_offset_ns(uint64_t v_start_ts, uint64_t a_start_ts);
size_t oracle_obs_encoder_audio_start_offset_size(uint64_t offset_frames, size_t blocksize);
bool oracle_obs_encoder_audio_start_buffer_offset(uint64_t first_raw_ts, uint64_t v_start_ts);
size_t oracle_obs_encoder_audio_start_push_size(size_t size, size_t offset_size);
bool oracle_obs_encoder_audio_start_can_send(size_t buffered, size_t framesize_bytes);
int64_t oracle_obs_encoder_audio_start_audio_pts(int64_t cur_pts, size_t framesize);
uint64_t oracle_obs_encoder_audio_start_frames_offset(uint64_t offset_ns, uint32_t samplerate);
uint64_t oracle_obs_encoder_audio_start_frames_duration(uint32_t frames, uint32_t samplerate);

/* The production adapter the Rust export calls, under its real names. */
#include "libobs/obs-encoder-receive-audio-fields.c.h"

void oracle_receive_audio(void *param, size_t mix_idx, struct audio_data *in);
#define receive_audio oracle_receive_audio
#include "libobs/obs-encoder-receive-audio.c.h"
#undef receive_audio

/* Planted mutants of the original, each one change. */
struct mutant_shape {
	bool no_first_clear;
	bool first_after_pause;
	bool no_pause_check;
	bool pause_on_input;
	bool gone_counts_as_paired;
	bool no_release;
	bool ignore_start_ts_set;
	bool no_truncate;
	bool no_clear;
	bool no_replay;
	bool replay_no_offset;
	bool start_at_packet;
	bool wait_pushes_nothing;
	bool packet_before_replay;
	bool step_on_failure;
	bool send_after_failure;
	bool no_send_loop;
	/* Not a mutant: the intentional difference of #7094. */
	bool recheck_start_ts_set;
};

static RA_TLS const struct mutant_shape *current_shape;

static void m_push_back_audio(struct obs_encoder *encoder, struct audio_data *data, size_t size, size_t offset_size)
{
	size = obs_encoder_audio_start_push_size(size, offset_size);
	if (!size)
		return;
	for (size_t i = 0; i < encoder->planes; i++)
		deque_push_back(&encoder->audio_input_buffer[i], data->data[i] + offset_size, size);
}

static void m_start_from_buffer(struct obs_encoder *encoder, uint64_t v_start_ts)
{
	size_t size = encoder->audio_input_buffer[0].size;
	struct audio_data audio = {0};
	size_t offset_size = 0;

	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		audio.data[i] = encoder->audio_input_buffer[i].data;
		memset(&encoder->audio_input_buffer[i], 0, sizeof(struct deque));
	}

	if (!current_shape->replay_no_offset &&
	    obs_encoder_audio_start_buffer_offset(encoder->first_raw_ts, v_start_ts))
		offset_size = calc_offset_size(encoder, v_start_ts, encoder->first_raw_ts);

	m_push_back_audio(encoder, &audio, size, offset_size);

	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		bfree(audio.data[i]);
}

static bool m_buffer_audio(struct obs_encoder *encoder, struct audio_data *data)
{
	const struct mutant_shape *m = current_shape;
	profile_start(buffer_audio_name);

	size_t size = obs_encoder_audio_start_size(data->frames, encoder->blocksize);
	size_t offset_size = 0;
	bool success = true;
	bool replay = false;
	bool has = false;

	struct obs_encoder *paired_encoder = NULL;
	if (encoder->paired_encoders.num) {
		paired_encoder = obs_weak_encoder_get_encoder(encoder->paired_encoders.array[0]);
	}
	has = paired_encoder != NULL || (m->gone_counts_as_paired && encoder->paired_encoders.num);

	if (obs_encoder_audio_start_paired(encoder->start_ts, has)) {
		uint64_t v_start_ts = 0;
		if (paired_encoder && (m->ignore_start_ts_set || os_atomic_load_bool(&paired_encoder->start_ts_set))) {
			uint64_t start_ts = paired_encoder->start_ts;
			if (!m->recheck_start_ts_set || os_atomic_load_bool(&paired_encoder->start_ts_set))
				v_start_ts = start_ts;
		}
		struct obs_encoder_audio_start_plan plan;

		if (obs_encoder_audio_start_no_video(v_start_ts)) {
			success = false;
			goto fail;
		}

		plan = obs_encoder_audio_start_packet(
			data->timestamp, obs_encoder_audio_start_frames_duration(data->frames, encoder->samplerate),
			v_start_ts);
		if (plan.wait) {
			success = false;
			goto fail;
		}

		if (plan.truncate && !m->no_truncate)
			offset_size = calc_offset_size(encoder, v_start_ts, data->timestamp);
		if (plan.clear && !m->no_clear)
			clear_audio(encoder);

		encoder->start_ts = m->start_at_packet ? data->timestamp : v_start_ts;

		if (plan.from_buffer && !m->no_replay) {
			if (m->packet_before_replay)
				replay = true;
			else
				m_start_from_buffer(encoder, v_start_ts);
		}

	} else if (obs_encoder_audio_start_unpaired(encoder->start_ts, has)) {
		encoder->start_ts = data->timestamp;
	}

fail:
	if (!(m->wait_pushes_nothing && !success))
		m_push_back_audio(encoder, data, size, offset_size);
	if (replay)
		m_start_from_buffer(encoder, encoder->start_ts);
	if (!m->no_release)
		obs_encoder_release(paired_encoder);

	profile_end(buffer_audio_name);
	return success;
}

static bool m_send_audio_data(struct obs_encoder *encoder)
{
	struct encoder_frame enc_frame;

	memset(&enc_frame, 0, sizeof(struct encoder_frame));

	for (size_t i = 0; i < encoder->planes; i++) {
		deque_pop_front(&encoder->audio_input_buffer[i], encoder->audio_output_buffer[i],
				encoder->framesize_bytes);

		enc_frame.data[i] = encoder->audio_output_buffer[i];
		enc_frame.linesize[i] = (uint32_t)encoder->framesize_bytes;
	}

	enc_frame.frames = (uint32_t)encoder->framesize;
	enc_frame.pts = encoder->cur_pts;

	bool ok = do_encode(encoder, &enc_frame, NULL);
	if (!ok && !current_shape->step_on_failure)
		return false;

	encoder->cur_pts = obs_encoder_audio_start_audio_pts(encoder->cur_pts, encoder->framesize);
	return ok;
}

static void mutant_receive_audio(void *param, size_t mix_idx, struct audio_data *in)
{
	const struct mutant_shape *m = current_shape;
	profile_start(receive_audio_name);

	struct obs_encoder *encoder = param;
	struct audio_data audio = *in;

	if (!m->first_after_pause && !os_atomic_load_bool(&encoder->first_received)) {
		encoder->first_raw_ts = audio.timestamp;
		os_atomic_set_bool(&encoder->first_received, true);
		if (!m->no_first_clear)
			clear_audio(encoder);
	}

	if (!m->no_pause_check &&
	    audio_pause_check(&encoder->pause, m->pause_on_input ? in : &audio, encoder->samplerate, sizeof(float)))
		goto end;

	if (m->first_after_pause && !os_atomic_load_bool(&encoder->first_received)) {
		encoder->first_raw_ts = audio.timestamp;
		os_atomic_set_bool(&encoder->first_received, true);
		clear_audio(encoder);
	}

	if (!m_buffer_audio(encoder, &audio))
		goto end;

	while (obs_encoder_audio_start_can_send(encoder->audio_input_buffer[0].size, encoder->framesize_bytes)) {
		bool sent = m_send_audio_data(encoder);
		if (m->no_send_loop || (!sent && !m->send_after_failure))
			break;
	}

	UNUSED_PARAMETER(mix_idx);

end:
	profile_end(receive_audio_name);
}

#undef obs_encoder_audio_start_frames_duration
#undef obs_encoder_audio_start_frames_offset
#undef obs_encoder_audio_start_audio_pts
#undef obs_encoder_audio_start_can_send
#undef obs_encoder_audio_start_push_size
#undef obs_encoder_audio_start_buffer_offset
#undef obs_encoder_audio_start_offset_size
#undef obs_encoder_audio_start_offset_ns
#undef obs_encoder_audio_start_packet
#undef obs_encoder_audio_start_no_video
#undef obs_encoder_audio_start_unpaired
#undef obs_encoder_audio_start_paired
#undef obs_encoder_audio_start_size
#undef do_encode
#undef audio_pause_check
#undef obs_encoder_release
#undef obs_weak_encoder_get_encoder
#undef os_atomic_set_bool
#undef os_atomic_load_bool
#undef profile_end
#undef profile_start

#define RA_MUTANTS 17

static const struct mutant_shape shapes[RA_MUTANTS] = {
	{.no_first_clear = true},      {.first_after_pause = true},     {.no_pause_check = true},
	{.pause_on_input = true},      {.gone_counts_as_paired = true}, {.no_release = true},
	{.ignore_start_ts_set = true}, {.no_truncate = true},           {.no_clear = true},
	{.no_replay = true},           {.replay_no_offset = true},      {.start_at_packet = true},
	{.wait_pushes_nothing = true}, {.packet_before_replay = true},  {.step_on_failure = true},
	{.send_after_failure = true},  {.no_send_loop = true},
};

/* The original with only the second start_ts_set load: the Rust's intended
 * behavior. */
static const struct mutant_shape fixed_shape = {.recheck_start_ts_set = true};

typedef void (*receive_audio_fn)(void *param, size_t mix_idx, struct audio_data *in);

#define RA_BLOCK sizeof(float)

static void fill(uint8_t *bytes, size_t size, unsigned seed)
{
	for (size_t k = 0; k < size; k++)
		bytes[k] = (uint8_t)(k * 7u + seed * 31u + 1u);
}

static void run_script(struct ra_log *log, receive_audio_fn fn, const struct ra_script *s)
{
	struct ra_run *run = calloc(1, sizeof(*run));
	if (!run)
		abort();
	run->log = log;
	run->script = s;
	run->encoder = calloc(1, sizeof(struct obs_encoder));
	run->paired = calloc(1, sizeof(struct obs_encoder));
	run->input = calloc(1, sizeof(struct audio_data));
	if (!run->encoder || !run->paired || !run->input)
		abort();

	struct obs_encoder *e = run->encoder;
	size_t planes = s->planes < RA_PLANES_MAX ? s->planes : RA_PLANES_MAX;
	e->planes = planes;
	e->samplerate = s->samplerate;
	e->blocksize = RA_BLOCK;
	e->framesize = s->framesize;
	e->framesize_bytes = s->framesize * RA_BLOCK;
	e->first_received = s->first_received != 0;
	e->first_raw_ts = s->first_raw_ts;
	e->start_ts = s->start_ts;
	e->start_ts_set = s->start_ts != 0;
	e->cur_pts = s->cur_pts;
	for (size_t i = 0; i < planes; i++) {
		e->audio_output_buffer[i] = calloc(1, e->framesize_bytes + 1);
		if (!e->audio_output_buffer[i])
			abort();
		size_t bytes = (size_t)s->buffered * RA_BLOCK;
		if (bytes) {
			uint8_t *pre = malloc(bytes);
			if (!pre)
				abort();
			fill(pre, bytes, 100 + (unsigned)i);
			deque_push_back(&e->audio_input_buffer[i], pre, bytes);
			free(pre);
		}
	}

	run->paired->start_ts = s->paired_start_ts;
	run->paired->start_ts_set = s->paired_start_ts_set != 0;
	da_init(e->paired_encoders);
	if (s->paired) {
		struct obs_weak_encoder *weak = &run->weak;
		da_push_back(e->paired_encoders, &weak);
	}

	struct audio_data *in = run->input;
	size_t packet_bytes = (size_t)s->frames * RA_BLOCK;
	for (size_t i = 0; i < planes; i++) {
		run->packet[i] = malloc(packet_bytes + RA_SLACK);
		if (!run->packet[i])
			abort();
		fill(run->packet[i], packet_bytes + RA_SLACK, (unsigned)i);
		in->data[i] = run->packet[i];
	}
	in->frames = s->frames;
	in->timestamp = s->timestamp;

	current_run = run;
	fn(e, 0, in);

	record(OP_RESULT, (int64_t)e->start_ts, (int64_t)e->first_raw_ts, e->first_received | (int64_t)run->held << 8,
	       e->cur_pts);
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		struct deque *dq = &e->audio_input_buffer[i];
		int64_t content = 0;
		if (dq->size) {
			uint8_t *copy = malloc(dq->size);
			if (!copy)
				abort();
			deque_peek_front(dq, copy, dq->size);
			content = digest(copy, dq->size);
			free(copy);
		}
		record(OP_DEQUE, (int64_t)i, (int64_t)dq->size, (int64_t)dq->capacity, content);
	}
	record(OP_RESULT, (int64_t)in->frames, (int64_t)in->timestamp, in->data[0] == run->packet[0], 0);
	current_run = NULL;

	for (size_t i = 0; i < MAX_AV_PLANES; i++)
		deque_free(&e->audio_input_buffer[i]);
	for (size_t i = 0; i < planes; i++) {
		free(e->audio_output_buffer[i]);
		free(run->packet[i]);
	}
	da_free(e->paired_encoders);
	free(run->input);
	free(run->paired);
	free(run->encoder);
	free(run);
}

/* Field by field: an entry has padding (#6035). */
static bool logs_equal(const struct ra_log *x, const struct ra_log *y)
{
	if (x->count != y->count)
		return false;
	unsigned count = x->count < RA_LOG_MAX ? x->count : RA_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		const struct ra_entry *a = &x->entries[i];
		const struct ra_entry *b = &y->entries[i];
		if (a->op != b->op)
			return false;
		for (unsigned k = 0; k < 4; k++)
			if (a->v[k] != b->v[k])
				return false;
	}
	return true;
}

/* Bit 0: the logs differ; bit 1: a log overflowed. */
static unsigned compare(receive_audio_fn expected, receive_audio_fn actual, const struct ra_script *s)
{
	struct ra_log *logs = calloc(2, sizeof(*logs));
	if (!logs)
		abort();
	run_script(&logs[0], expected, s);
	run_script(&logs[1], actual, s);
	unsigned result = 0;
	if (logs[0].count > RA_LOG_MAX || logs[1].count > RA_LOG_MAX)
		result |= 2;
	if (!logs_equal(&logs[0], &logs[1]))
		result |= 1;
	free(logs);
	return result;
}

unsigned oracle_encoder_receive_audio_probe(receive_audio_fn actual, const struct ra_script *script);
unsigned oracle_encoder_receive_audio_fixed_probe(receive_audio_fn actual, const struct ra_script *script);
unsigned oracle_encoder_receive_audio_fixed_differs(const struct ra_script *script);
unsigned oracle_encoder_receive_audio_mutants(void);
unsigned oracle_encoder_receive_audio_mutant_probe(unsigned index, const struct ra_script *script);
size_t oracle_encoder_receive_audio_script_size(void);
size_t oracle_encoder_receive_audio_layout(unsigned which);
unsigned oracle_encoder_receive_audio_log(receive_audio_fn fn, const struct ra_script *script,
					  int64_t out[RA_LOG_MAX][5]);

size_t oracle_encoder_receive_audio_script_size(void)
{
	return sizeof(struct ra_script);
}

/* 0: struct audio_data, 1: its frames, 2: its timestamp, 3: struct
 * encoder_frame. */
size_t oracle_encoder_receive_audio_layout(unsigned which)
{
	switch (which) {
	case 0:
		return sizeof(struct audio_data);
	case 1:
		return offsetof(struct audio_data, frames);
	case 2:
		return offsetof(struct audio_data, timestamp);
	case 3:
		return sizeof(struct encoder_frame);
	default:
		return 0;
	}
}

/* The original against the Rust export. */
unsigned oracle_encoder_receive_audio_probe(receive_audio_fn actual, const struct ra_script *script)
{
	return compare(oracle_receive_audio, actual, script);
}

/* One run's log (op, then its four values), for the Rust test to read; the
 * entry count. fn NULL runs the original. */
unsigned oracle_encoder_receive_audio_log(receive_audio_fn fn, const struct ra_script *script,
					  int64_t out[RA_LOG_MAX][5])
{
	struct ra_log *log = calloc(1, sizeof(*log));
	if (!log)
		abort();
	run_script(log, fn ? fn : oracle_receive_audio, script);
	unsigned count = log->count < RA_LOG_MAX ? log->count : RA_LOG_MAX;
	for (unsigned i = 0; i < count; i++) {
		out[i][0] = log->entries[i].op;
		for (unsigned k = 0; k < 4; k++)
			out[i][k + 1] = log->entries[i].v[k];
	}
	unsigned total = log->count;
	free(log);
	return total;
}

/* The fixed copy against the Rust export, on any script. */
unsigned oracle_encoder_receive_audio_fixed_probe(receive_audio_fn actual, const struct ra_script *script)
{
	current_shape = &fixed_shape;
	unsigned result = compare(mutant_receive_audio, actual, script);
	current_shape = NULL;
	return result;
}

/* The original against the fixed copy: where the intentional difference
 * is seen. */
unsigned oracle_encoder_receive_audio_fixed_differs(const struct ra_script *script)
{
	current_shape = &fixed_shape;
	unsigned result = compare(oracle_receive_audio, mutant_receive_audio, script);
	current_shape = NULL;
	return result;
}

unsigned oracle_encoder_receive_audio_mutants(void)
{
	return RA_MUTANTS;
}

/* The original against planted mutant `index`; bit 0 when it differs. */
unsigned oracle_encoder_receive_audio_mutant_probe(unsigned index, const struct ra_script *script)
{
	if (index >= RA_MUTANTS)
		return 0;
	current_shape = &shapes[index];
	unsigned result = compare(oracle_receive_audio, mutant_receive_audio, script);
	current_shape = NULL;
	return result;
}
