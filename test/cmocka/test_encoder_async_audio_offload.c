/* Tier 2 test for lock-free async audio encoder offload (#6569, Refs #6559):
 *
 * Verifies on hybrid libobs (and correctness parity on libobs-c-reference):
 * 1. RT audio thread decoupling & multi-track parallel overlap:
 *    - info.encode() runs off audio-io's RT thread on distinct per-encoder
 *      worker threads across 4 active audio tracks.
 *    - All 4 encoders overlap concurrently (max_in_flight == 4) rather than
 *      blocking audio-io serially.
 * 2. Exact timestamp, first_raw_ts, cur_pts, sample ramp, pause/resume and
 *    graceful stop/drain parity across all 4 tracks.
 * 3. Audio encode error -> full_stop() -> remove_connection(encoder, false)
 *    running on the worker thread does not deadlock and allows clean restart.
 * 4. 100 consecutive start/encode/stop cycles complete cleanly with zero
 *    leaks or races under ASan/UBSan/LSan.
 * 5. An encode call that takes longer than the worker's queue holds does not
 *    move the audio after it (#8173). */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#include "obs-internal.h"
#include <media-io/audio-io.h>
#include <util/platform.h>
#include <util/threading.h>

#define OUTPUT_ID "test_async_audio_offload_output"
#define AENC_ID "test_async_audio_offload_encoder"
#define NUM_TRACKS 4
#define RATE 48000
#define FRAMESIZE 1024
#define WAIT_MS 10000
#define POLL_MS 2
#define MAX_RECORDED 256
#define RAMP_SCALE 8388608.0f
#define STRESS_CYCLES 100
/* The worker queues 64 packets, 1365 ms at 48 kHz. */
#define STALL_AT 3
#define STALL_MS 1800

static bool obs_up;

static bool env_has_c_reference(const char *name)
{
	const char *val = getenv(name);
	return val && (strstr(val, "libobs-c-reference") != NULL || strstr(val, "obs-c-reference") != NULL);
}

static bool running_c_reference(void)
{
	return env_has_c_reference("LD_LIBRARY_PATH") || env_has_c_reference("DYLD_FRAMEWORK_PATH") ||
	       env_has_c_reference("PATH");
}

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (lvl > LOG_WARNING)
		return;
	char text[512];
	vsnprintf(text, sizeof(text), msg, args);
	fprintf(stderr, "%s\n", text);
}

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "async audio offload test";
}

struct track_record {
	size_t encodes;
	int64_t pts[MAX_RECORDED];
	uint32_t frames[MAX_RECORDED];
	uint64_t first_sample[MAX_RECORDED][2];
	uint64_t last_sample[MAX_RECORDED];
	bool stereo_match[MAX_RECORDED];
	bool monotonic_ok[MAX_RECORDED];
	size_t ramp_jumps[MAX_RECORDED];
	pthread_t encode_thread;
	bool has_encode_thread;
	bool ran_on_audio_thread;
};

struct encoder_state {
	size_t track_idx;
	obs_encoder_t *encoder;
	volatile long fail_at;
	volatile long stall_at;
	volatile long encode_count;
};

struct output_state {
	obs_output_t *output;
	volatile bool active;
	volatile long null_packets;
	volatile long audio_packets;
};

static struct harness {
	audio_t *audio;
	pthread_mutex_t mutex;
	uint64_t ramp;
	uint64_t first_packet_ts;
	uint64_t last_packet_ts;
	size_t input_packets;
	pthread_t audio_thread;
	bool has_audio_thread;

	/* Overlap barrier state for parallel encode check */
	volatile bool probe_overlap;
	volatile long in_flight;
	volatile long max_in_flight;
	os_event_t *overlap_done;
	volatile bool track_probed[NUM_TRACKS];

	struct track_record tracks[NUM_TRACKS];
} h;

static uint8_t dummy_payload[4] = {0xAA, 0xBB, 0xCC, 0xDD};

static uint64_t ramp_index(float value)
{
	return (uint64_t)(value * RAMP_SCALE + 0.5f);
}

static void record_max_long(volatile long *slot, long value)
{
	long cur = os_atomic_load_long(slot);
	while (value > cur && !os_atomic_compare_swap_long(slot, cur, value))
		cur = os_atomic_load_long(slot);
}

static void reset_harness(void)
{
	pthread_mutex_lock(&h.mutex);
	h.ramp = 0;
	h.first_packet_ts = 0;
	h.last_packet_ts = 0;
	h.input_packets = 0;
	h.has_audio_thread = false;
	memset(h.tracks, 0, sizeof(h.tracks));
	pthread_mutex_unlock(&h.mutex);

	os_atomic_set_bool(&h.probe_overlap, false);
	os_atomic_set_long(&h.in_flight, 0);
	os_atomic_set_long(&h.max_in_flight, 0);
	for (size_t i = 0; i < NUM_TRACKS; i++)
		os_atomic_set_bool(&h.track_probed[i], false);
	if (h.overlap_done)
		os_event_reset(h.overlap_done);
}

static bool audio_input_cb(void *param, uint64_t start_ts, uint64_t end_ts, uint64_t *new_ts, uint32_t active_mixers,
			   struct audio_output_data *mixes)
{
	(void)param;
	(void)end_ts;
	(void)active_mixers;

	pthread_mutex_lock(&h.mutex);
	if (!h.has_audio_thread) {
		h.audio_thread = pthread_self();
		h.has_audio_thread = true;
	}
	uint64_t n = h.ramp;
	if (h.input_packets == 0)
		h.first_packet_ts = start_ts;
	h.last_packet_ts = start_ts;
	h.input_packets++;
	h.ramp += AUDIO_OUTPUT_FRAMES;
	pthread_mutex_unlock(&h.mutex);

	for (size_t mix = 0; mix < NUM_TRACKS; mix++) {
		for (size_t c = 0; c < 2; c++) {
			float *out = mixes[mix].data[c];
			for (size_t i = 0; i < AUDIO_OUTPUT_FRAMES; i++)
				out[i] = (float)(n + i) / RAMP_SCALE;
		}
	}

	*new_ts = start_ts;
	return true;
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	struct encoder_state *es = bzalloc(sizeof(*es));
	es->encoder = encoder;
	es->track_idx = settings ? (size_t)obs_data_get_int(settings, "track_idx") : 0;
	long fail_at = settings ? (long)obs_data_get_int(settings, "fail_at") : 0;
	os_atomic_set_long(&es->fail_at, fail_at);
	os_atomic_set_long(&es->stall_at, settings ? (long)obs_data_get_int(settings, "stall_at") : 0);
	return es;
}

static void encoder_destroy(void *data)
{
	bfree(data);
}

static size_t encoder_frame_size(void *data)
{
	(void)data;
	return FRAMESIZE;
}

static bool encoder_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	struct encoder_state *es = data;
	size_t idx = es->track_idx < NUM_TRACKS ? es->track_idx : 0;
	long call_num = os_atomic_inc_long(&es->encode_count);

	long fail_at = os_atomic_load_long(&es->fail_at);
	if (fail_at > 0 && call_num == fail_at) {
		*received = false;
		return false;
	}

	if (call_num == os_atomic_load_long(&es->stall_at))
		os_sleep_ms(STALL_MS);

	/* Deterministic parallel overlap barrier: each track enters once while
	 * probe_overlap is armed. Under serial synchronous encoding, in_flight
	 * can never exceed 1 and the first track times out after 150 ms. Under
	 * parallel per-encoder worker threads, all 4 tracks arrive within a few
	 * milliseconds, in_flight hits NUM_TRACKS and overlap_done fires right
	 * away. */
	if (os_atomic_load_bool(&h.probe_overlap) && !os_atomic_exchange_bool(&h.track_probed[idx], true)) {
		long cur = os_atomic_inc_long(&h.in_flight);
		record_max_long(&h.max_in_flight, cur);
		if (cur >= NUM_TRACKS)
			os_event_signal(h.overlap_done);
		else
			os_event_timedwait(h.overlap_done, 150);
		os_atomic_dec_long(&h.in_flight);
	}

	const float *ch0 = (const float *)frame->data[0];
	const float *ch1 = (const float *)frame->data[1];
	bool stereo = ch0 != NULL && ch1 != NULL && frame->frames > 0;
	bool monotonic = stereo;
	size_t jumps = 0;
	uint64_t first0 = stereo ? ramp_index(ch0[0]) : UINT64_MAX;
	uint64_t first1 = stereo ? ramp_index(ch1[0]) : UINT64_MAX;
	uint64_t prev = first0;
	if (stereo && first0 != first1)
		stereo = false;
	for (uint32_t i = 1; stereo && i < frame->frames; i++) {
		uint64_t s0 = ramp_index(ch0[i]);
		uint64_t s1 = ramp_index(ch1[i]);
		if (s0 != s1)
			stereo = false;
		if (s0 <= prev)
			monotonic = false;
		else if (s0 != prev + 1)
			jumps++;
		prev = s0;
	}

	pthread_t self = pthread_self();
	pthread_mutex_lock(&h.mutex);
	struct track_record *tr = &h.tracks[idx];
	if (!tr->has_encode_thread) {
		tr->encode_thread = self;
		tr->has_encode_thread = true;
	}
	if (h.has_audio_thread && pthread_equal(self, h.audio_thread))
		tr->ran_on_audio_thread = true;
	size_t k = tr->encodes++;
	if (k < MAX_RECORDED) {
		tr->pts[k] = frame->pts;
		tr->frames[k] = frame->frames;
		tr->first_sample[k][0] = first0;
		tr->first_sample[k][1] = first1;
		tr->last_sample[k] = prev;
		tr->stereo_match[k] = stereo;
		tr->monotonic_ok[k] = monotonic;
		tr->ramp_jumps[k] = jumps;
	}
	pthread_mutex_unlock(&h.mutex);

	packet->type = OBS_ENCODER_AUDIO;
	packet->data = dummy_payload;
	packet->size = sizeof(dummy_payload);
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->keyframe = true;
	*received = true;
	return true;
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	struct output_state *os = bzalloc(sizeof(*os));
	os->output = output;
	return os;
}

static void output_destroy(void *data)
{
	bfree(data);
}

static bool output_start(void *data)
{
	struct output_state *os = data;
	if (!obs_output_can_begin_data_capture(os->output, 0))
		return false;
	if (!obs_output_initialize_encoders(os->output, 0))
		return false;
	os_atomic_set_bool(&os->active, true);
	return obs_output_begin_data_capture(os->output, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	struct output_state *os = data;
	if (ts && os_atomic_exchange_bool(&os->active, false))
		obs_output_end_data_capture(os->output);
}

static void output_packet(void *data, struct encoder_packet *packet)
{
	struct output_state *os = data;
	if (!packet) {
		os_atomic_inc_long(&os->null_packets);
		if (os_atomic_exchange_bool(&os->active, false))
			obs_output_signal_stop(os->output, OBS_OUTPUT_ENCODE_ERROR);
		return;
	}
	os_atomic_inc_long(&os->audio_packets);
}

static bool wait_output_inactive(obs_output_t *output)
{
	for (int ms = 0; ms < WAIT_MS; ms += POLL_MS) {
		if (!obs_output_active(output))
			return true;
		os_sleep_ms(POLL_MS);
	}
	return !obs_output_active(output);
}

static bool wait_all_tracks_encodes(size_t num_tracks, size_t target)
{
	for (int ms = 0; ms < WAIT_MS; ms += POLL_MS) {
		bool ready = true;
		pthread_mutex_lock(&h.mutex);
		for (size_t i = 0; i < num_tracks; i++) {
			if (h.tracks[i].encodes < target) {
				ready = false;
				break;
			}
		}
		pthread_mutex_unlock(&h.mutex);
		if (ready)
			return true;
		os_sleep_ms(POLL_MS);
	}
	return false;
}

static obs_encoder_t *create_track_encoder(size_t idx, const char *name, int64_t fail_at)
{
	obs_data_t *settings = obs_data_create();
	assert_non_null(settings);
	obs_data_set_int(settings, "track_idx", (long long)idx);
	obs_data_set_int(settings, "fail_at", (long long)fail_at);
	obs_encoder_t *enc = obs_audio_encoder_create(AENC_ID, name, settings, idx, NULL);
	obs_data_release(settings);
	assert_non_null(enc);
	obs_encoder_set_audio(enc, h.audio);
	return enc;
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}

	struct obs_encoder_info aenc = {
		.id = AENC_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encoder_encode,
		.get_frame_size = encoder_frame_size,
	};
	obs_register_encoder(&aenc);

	struct obs_output_info output = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK_AUDIO,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);

	assert_int_equal(pthread_mutex_init(&h.mutex, NULL), 0);
	assert_int_equal(os_event_init(&h.overlap_done, OS_EVENT_TYPE_MANUAL), 0);

	struct audio_output_info ai = {
		.name = "async offload audio",
		.samples_per_sec = RATE,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.speakers = SPEAKERS_STEREO,
		.input_callback = audio_input_cb,
	};
	if (audio_output_open(&h.audio, &ai) != AUDIO_OUTPUT_SUCCESS) {
		fprintf(stderr, "audio_output_open failed: cases skip\n");
		os_event_destroy(h.overlap_done);
		h.overlap_done = NULL;
		pthread_mutex_destroy(&h.mutex);
		obs_shutdown();
		return 0;
	}

	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		audio_output_close(h.audio);
		h.audio = NULL;
		os_event_destroy(h.overlap_done);
		h.overlap_done = NULL;
		pthread_mutex_destroy(&h.mutex);
		obs_shutdown();
	}
	return 0;
}

/* 1. RT audio thread decoupling + 4-track concurrent parallel encoding. */
static void rt_audio_thread_decoupled_and_parallel_overlap(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	reset_harness();
	os_atomic_set_bool(&h.probe_overlap, true);

	obs_output_t *output = obs_output_create(OUTPUT_ID, "parallel-out", NULL, NULL);
	assert_non_null(output);
	obs_encoder_t *encs[NUM_TRACKS];
	for (size_t i = 0; i < NUM_TRACKS; i++) {
		char name[32];
		snprintf(name, sizeof(name), "parallel-aenc-%zu", i);
		encs[i] = create_track_encoder(i, name, 0);
		obs_output_set_audio_encoder(output, encs[i], i);
	}

	assert_true(obs_output_start(output));
	bool got = wait_all_tracks_encodes(NUM_TRACKS, 4);
	obs_output_stop(output);
	bool stopped = wait_output_inactive(output);

	assert_true(got);
	assert_true(stopped);

	/* Snapshot results after stop (no workers running). */
	struct track_record snap[NUM_TRACKS];
	pthread_mutex_lock(&h.mutex);
	memcpy(snap, h.tracks, sizeof(snap));
	pthread_mutex_unlock(&h.mutex);
	long peak_in_flight = os_atomic_load_long(&h.max_in_flight);

	if (!running_c_reference()) {
		for (size_t i = 0; i < NUM_TRACKS; i++) {
			if (!snap[i].has_encode_thread || snap[i].ran_on_audio_thread) {
				fprintf(stderr, "track %zu encoded synchronously on the RT audio thread\n", i);
				fail();
			}
			for (size_t j = i + 1; j < NUM_TRACKS; j++) {
				if (pthread_equal(snap[i].encode_thread, snap[j].encode_thread)) {
					fprintf(stderr, "tracks %zu and %zu shared one encode thread\n", i, j);
					fail();
				}
			}
		}
		if (peak_in_flight < NUM_TRACKS) {
			fprintf(stderr, "expected %d concurrent parallel encodes, saw peak %ld\n", NUM_TRACKS,
				peak_in_flight);
			fail();
		}
	}

	obs_output_release(output);
	for (size_t i = 0; i < NUM_TRACKS; i++)
		obs_encoder_release(encs[i]);
}

/* 2. Exact ramp, pts, first_raw_ts, pause/resume and graceful drain parity. */
static void exact_ramp_pts_pause_and_drain_parity(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	reset_harness();

	obs_output_t *output = obs_output_create(OUTPUT_ID, "parity-out", NULL, NULL);
	assert_non_null(output);
	obs_encoder_t *encs[NUM_TRACKS];
	for (size_t i = 0; i < NUM_TRACKS; i++) {
		char name[32];
		snprintf(name, sizeof(name), "parity-aenc-%zu", i);
		encs[i] = create_track_encoder(i, name, 0);
		obs_output_set_audio_encoder(output, encs[i], i);
	}

	assert_true(obs_output_start(output));
	assert_true(wait_all_tracks_encodes(NUM_TRACKS, 6));

	/* Verify first_raw_ts was captured on every track before pause. */
	uint64_t first_ts[NUM_TRACKS];
	for (size_t i = 0; i < NUM_TRACKS; i++) {
		assert_true(os_atomic_load_bool(&encs[i]->first_received));
		first_ts[i] = encs[i]->first_raw_ts;
		assert_true(first_ts[i] > 0);
	}

	/* Exercise a clean pause + unpause window (~64 ms pause on the audio clock). */
	pthread_mutex_lock(&h.mutex);
	uint64_t now_audio = h.last_packet_ts;
	pthread_mutex_unlock(&h.mutex);
	uint64_t pkt_ns = audio_frames_to_ns(RATE, AUDIO_OUTPUT_FRAMES);
	uint64_t pause_start = now_audio + 2 * pkt_ns;
	uint64_t pause_end = pause_start + 3 * pkt_ns;
	for (size_t i = 0; i < NUM_TRACKS; i++) {
		pthread_mutex_lock(&encs[i]->pause.mutex);
		encs[i]->pause.ts_start = pause_start;
		encs[i]->pause.ts_end = pause_end;
		encs[i]->pause.ts_offset += pause_end - pause_start;
		pthread_mutex_unlock(&encs[i]->pause.mutex);
	}

	/* Wait for frames beyond the pause window to encode cleanly. */
	assert_true(wait_all_tracks_encodes(NUM_TRACKS, 14));

	obs_output_stop(output);
	assert_true(wait_output_inactive(output));

	/* After stop completes, zero additional encodes may arrive. */
	size_t frozen[NUM_TRACKS];
	pthread_mutex_lock(&h.mutex);
	for (size_t i = 0; i < NUM_TRACKS; i++)
		frozen[i] = h.tracks[i].encodes;
	pthread_mutex_unlock(&h.mutex);

	os_sleep_ms(60);

	struct track_record snap[NUM_TRACKS];
	pthread_mutex_lock(&h.mutex);
	memcpy(snap, h.tracks, sizeof(snap));
	pthread_mutex_unlock(&h.mutex);

	for (size_t i = 0; i < NUM_TRACKS; i++) {
		assert_int_equal(snap[i].encodes, frozen[i]);
		size_t count = snap[i].encodes < MAX_RECORDED ? snap[i].encodes : MAX_RECORDED;
		assert_true(count >= 14);
		/* Every track starts on a clean packet boundary and steps pts by FRAMESIZE.
		 * Across the single pause/unpause window, at most one splice jump may
		 * occur either inside a frame or between consecutive frames, while
		 * stereo channel equality and strict monotonicity hold everywhere. */
		assert_int_equal(snap[i].first_sample[0][0] % AUDIO_OUTPUT_FRAMES, 0);
		size_t total_jumps = 0;
		for (size_t k = 0; k < count; k++) {
			assert_int_equal(snap[i].frames[k], FRAMESIZE);
			assert_int_equal(snap[i].pts[k], (int64_t)(k * FRAMESIZE));
			assert_true(snap[i].stereo_match[k]);
			assert_true(snap[i].monotonic_ok[k]);
			assert_int_equal(snap[i].first_sample[k][0], snap[i].first_sample[k][1]);
			total_jumps += snap[i].ramp_jumps[k];
			if (k > 0) {
				assert_true(snap[i].first_sample[k][0] > snap[i].last_sample[k - 1]);
				if (snap[i].first_sample[k][0] != snap[i].last_sample[k - 1] + 1)
					total_jumps++;
			}
		}
		/* Exactly one pause gap across the whole recorded sequence. */
		assert_int_equal(total_jumps, 1);
		uint64_t total_span = snap[i].first_sample[count - 1][0] - snap[i].first_sample[0][0];
		uint64_t unpaused_span = (uint64_t)(count - 1) * FRAMESIZE;
		assert_true(total_span > unpaused_span);
	}

	obs_output_release(output);
	for (size_t i = 0; i < NUM_TRACKS; i++)
		obs_encoder_release(encs[i]);
}

/* 3. Encode error -> full_stop() -> remove_connection(encoder, false) on the
 *    worker thread must never deadlock, and the encoder restarts cleanly. */
static void audio_encode_error_full_stop_no_deadlock(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	reset_harness();

	obs_output_t *output = obs_output_create(OUTPUT_ID, "error-out", NULL, NULL);
	assert_non_null(output);
	obs_encoder_t *enc = create_track_encoder(0, "error-aenc", 3);
	obs_output_set_audio_encoder(output, enc, 0);

	assert_true(obs_output_start(output));
	/* Encoder fails on call 3 -> full_stop() -> output stops automatically. */
	if (!wait_output_inactive(output)) {
		fprintf(stderr, "output hung after audio encode error (full_stop deadlock)\n");
		fail();
	}
	assert_false(obs_encoder_active(enc));

	/* Clear fail_at in encoder settings and restart to prove clean recovery. */
	obs_data_t *settings = obs_encoder_get_settings(enc);
	assert_non_null(settings);
	obs_data_set_int(settings, "fail_at", 0);
	obs_encoder_update(enc, settings);
	obs_data_release(settings);

	reset_harness();
	assert_true(obs_output_start(output));
	assert_true(wait_all_tracks_encodes(1, 3));
	obs_output_stop(output);
	assert_true(wait_output_inactive(output));

	obs_output_release(output);
	obs_encoder_release(enc);
}

/* 4. 100 rapid start/encode/stop cycles with zero leaked threads or memory. */
static void start_stop_restart_stress(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_output_t *output = obs_output_create(OUTPUT_ID, "stress-out", NULL, NULL);
	assert_non_null(output);
	obs_encoder_t *enc0 = create_track_encoder(0, "stress-aenc-0", 0);
	obs_encoder_t *enc1 = create_track_encoder(1, "stress-aenc-1", 0);
	obs_output_set_audio_encoder(output, enc0, 0);
	obs_output_set_audio_encoder(output, enc1, 1);

	for (int cycle = 0; cycle < STRESS_CYCLES; cycle++) {
		reset_harness();
		assert_true(obs_output_start(output));
		assert_true(wait_all_tracks_encodes(2, 1));
		obs_output_stop(output);
		assert_true(wait_output_inactive(output));
	}

	obs_output_release(output);
	obs_encoder_release(enc0);
	obs_encoder_release(enc1);
}

/* 5. One encode call takes 1.8 s. Every sample tells its own position, so each
 *    frame after it must still be at its pts, or be silent where the queue was
 *    full. The C encodes on the audio thread, which waits and catches up, so
 *    it has no silent frame. */
static void stalled_encoder_keeps_later_audio_in_place(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	reset_harness();

	obs_output_t *output = obs_output_create(OUTPUT_ID, "stall-out", NULL, NULL);
	assert_non_null(output);
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "stall_at", STALL_AT);
	obs_encoder_t *enc = obs_audio_encoder_create(AENC_ID, "stall-aenc", settings, 0, NULL);
	obs_data_release(settings);
	assert_non_null(enc);
	obs_encoder_set_audio(enc, h.audio);
	obs_output_set_audio_encoder(output, enc, 0);

	assert_true(obs_output_start(output));
	bool got = wait_all_tracks_encodes(1, STALL_AT + STALL_MS * RATE / 1000 / FRAMESIZE + 16);
	obs_output_stop(output);
	assert_true(wait_output_inactive(output));
	assert_true(got);

	struct track_record snap;
	pthread_mutex_lock(&h.mutex);
	snap = h.tracks[0];
	pthread_mutex_unlock(&h.mutex);

	size_t count = snap.encodes < MAX_RECORDED ? snap.encodes : MAX_RECORDED;
	size_t silent = 0;
	size_t misplaced = 0;
	int64_t shift = 0;
	for (size_t k = 0; k < count; k++) {
		assert_int_equal(snap.pts[k], (int64_t)(k * FRAMESIZE));
		if (k > 0 && snap.first_sample[k][0] == 0 && snap.last_sample[k] == 0) {
			silent++;
			continue;
		}
		assert_true(snap.stereo_match[k]);
		assert_true(snap.monotonic_ok[k]);
		assert_int_equal(snap.ramp_jumps[k], 0);
		shift = (int64_t)(snap.first_sample[k][0] - snap.first_sample[0][0]) - snap.pts[k];
		if (shift != 0)
			misplaced++;
	}
	fprintf(stderr, "%zu frames, %zu silent, %zu misplaced, the last one by %lld ms\n", count, silent, misplaced,
		(long long)(shift * 1000 / RATE));
	assert_int_equal(misplaced, 0);
	/* The last frame has sound again. */
	assert_true(snap.last_sample[count - 1] > 0);
	if (running_c_reference())
		assert_int_equal(silent, 0);

	obs_output_release(output);
	obs_encoder_release(enc);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(rt_audio_thread_decoupled_and_parallel_overlap),
		cmocka_unit_test(exact_ramp_pts_pause_and_drain_parity),
		cmocka_unit_test(audio_encode_error_full_stop_no_deadlock),
		cmocka_unit_test(start_stop_restart_stress),
		cmocka_unit_test(stalled_encoder_keeps_later_audio_in_place),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
