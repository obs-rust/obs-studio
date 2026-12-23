/* Parallel multi-encoder execution in gpu_encode_thread() (#6573):
 *
 * 1. Three active texture encoders on disjoint outputs must execute both
 *    encode_texture2() and packet delivery concurrently (proven with a
 *    deterministic rendezvous barrier; no wall-clock thresholds).
 * 2. Two active texture encoders sharing a non-interleaved video-only output
 *    still run encode_texture2() concurrently while serializing the shared
 *    output's encoded_packet() callback so default_encoded_callback() cannot
 *    race.
 * 3. Concurrent encode failures (including early *next_key = lock_key failures)
 *    across both disjoint AV outputs and a shared multitrack AV output stop
 *    cleanly without deadlock, and a subsequent encode session recovers.
 * 4. Dynamic start/stop churn of secondary texture encoders (including a
 *    frame-rate divisor encoder) while a primary texture encoder runs finishes
 *    cleanly without leaks or races.
 * 5. An encoder that keeps discarding inputs (success with *next_key =
 *    lock_key) while it emits older frames must not grow
 *    encoder_packet_times, and every packet still has its timing.
 *
 * Needs core video with libobs-opengl (runs under xvfb-run on Linux and skips
 * without a display or texture encode path).
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <errno.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

#include <obs.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>
#include "obs-internal.h"

#define TEX_VENC_ID "test_gpu_par_tex_venc"
#define AENC_ID "test_gpu_par_aenc"
#define VIDEO_OUT_ID "test_gpu_par_video_out"
#define MULTI_VIDEO_OUT_ID "test_gpu_par_multi_video_out"
#define AV_OUT_ID "test_gpu_par_av_out"
#define MULTI_AV_OUT_ID "test_gpu_par_multi_av_out"

#define MAX_SLOTS 8
#define TIMEOUT_MS 10000
#define BARRIER_TIMEOUT_MS 1000
/* An attempt that times out is re-armed: the main thread can arm in the middle
 * of a frame, after one slot of that frame has already passed, and the other
 * slots then wait for it until the barrier times out (#7059). A real
 * serialization times out on every attempt. */
#define RENDEZVOUS_ATTEMPTS 5

struct rendezvous {
	pthread_mutex_t mutex;
	pthread_cond_t cond;
	int target;
	int active;
	int max_active;
	int arrived;
	bool armed;
	bool reached;
	bool timed_out;
	bool slot_seen[MAX_SLOTS];
};

static void rendezvous_init(struct rendezvous *r)
{
	memset(r, 0, sizeof(*r));
	assert_int_equal(pthread_mutex_init(&r->mutex, NULL), 0);
	assert_int_equal(pthread_cond_init(&r->cond, NULL), 0);
}

static void rendezvous_destroy(struct rendezvous *r)
{
	pthread_cond_destroy(&r->cond);
	pthread_mutex_destroy(&r->mutex);
}

static void rendezvous_arm(struct rendezvous *r, int target)
{
	pthread_mutex_lock(&r->mutex);
	/* A waiter released by the previous attempt still has to leave. */
	while (r->active > 0)
		pthread_cond_wait(&r->cond, &r->mutex);
	r->target = target;
	r->active = 0;
	r->max_active = 0;
	r->arrived = 0;
	r->armed = true;
	r->reached = false;
	r->timed_out = false;
	memset(r->slot_seen, 0, sizeof(r->slot_seen));
	pthread_mutex_unlock(&r->mutex);
}

static void rendezvous_disarm(struct rendezvous *r)
{
	pthread_mutex_lock(&r->mutex);
	r->armed = false;
	pthread_cond_broadcast(&r->cond);
	pthread_mutex_unlock(&r->mutex);
}

/* Enters the rendezvous once per armed slot; blocks until all `target` slots
 * are inside concurrently or BARRIER_TIMEOUT_MS elapses. */
static void rendezvous_enter(struct rendezvous *r, int slot)
{
	if (slot < 0 || slot >= MAX_SLOTS)
		return;

	pthread_mutex_lock(&r->mutex);
	if (!r->armed || r->reached || r->timed_out || r->slot_seen[slot]) {
		pthread_mutex_unlock(&r->mutex);
		return;
	}

	r->slot_seen[slot] = true;
	r->active++;
	if (r->active > r->max_active)
		r->max_active = r->active;
	r->arrived++;

	if (r->arrived >= r->target) {
		r->reached = true;
		pthread_cond_broadcast(&r->cond);
	} else {
		struct timespec ts;
		clock_gettime(CLOCK_REALTIME, &ts);
		ts.tv_sec += BARRIER_TIMEOUT_MS / 1000;
		ts.tv_nsec += (long)(BARRIER_TIMEOUT_MS % 1000) * 1000000L;
		if (ts.tv_nsec >= 1000000000L) {
			ts.tv_sec += 1;
			ts.tv_nsec -= 1000000000L;
		}
		while (r->armed && !r->reached && !r->timed_out) {
			int rc = pthread_cond_timedwait(&r->cond, &r->mutex, &ts);
			if (rc == ETIMEDOUT) {
				r->timed_out = true;
				pthread_cond_broadcast(&r->cond);
				break;
			}
		}
	}

	r->active--;
	if (r->active == 0)
		pthread_cond_broadcast(&r->cond);
	pthread_mutex_unlock(&r->mutex);
}

static bool rendezvous_wait_done(struct rendezvous *r, int *out_max_active, bool *out_reached)
{
	for (int i = 0; i < TIMEOUT_MS / 10; i++) {
		pthread_mutex_lock(&r->mutex);
		bool done = r->reached || r->timed_out;
		if (done) {
			*out_max_active = r->max_active;
			*out_reached = r->reached;
			pthread_mutex_unlock(&r->mutex);
			return true;
		}
		pthread_mutex_unlock(&r->mutex);
		os_sleep_ms(10);
	}
	pthread_mutex_lock(&r->mutex);
	*out_max_active = r->max_active;
	*out_reached = r->reached;
	pthread_mutex_unlock(&r->mutex);
	return false;
}

/* Arms, waits and disarms until all `target` slots meet once, or
 * RENDEZVOUS_ATTEMPTS attempts time out. Reports the largest max_active seen. */
static void rendezvous_run(struct rendezvous *r, int target, int *out_max_active, bool *out_reached)
{
	*out_max_active = 0;
	*out_reached = false;
	for (int attempt = 0; attempt < RENDEZVOUS_ATTEMPTS && !*out_reached; attempt++) {
		int max_active = 0;
		rendezvous_arm(r, target);
		rendezvous_wait_done(r, &max_active, out_reached);
		rendezvous_disarm(r);
		if (max_active > *out_max_active)
			*out_max_active = max_active;
	}
}

/* ------------------------------------------------------------------------- */
/* Test harness state */

struct enc_slot_state {
	volatile long encodes;
	volatile bool fail_armed;
	volatile bool revert_next_key_on_fail;
	volatile long failed_calls;
	uint8_t payload[16];
};

struct out_slot_state {
	volatile long packets;
	volatile long null_packets;
	volatile long concurrent_now;
	volatile long concurrent_max;
	int64_t last_pts;
	bool has_pts;
	bool monotonic_ok;
	bool hold_in_callback;
};

struct harness {
	struct rendezvous encode_rv;
	struct rendezvous deliver_rv;
	struct enc_slot_state enc[MAX_SLOTS];
	struct out_slot_state out[MAX_SLOTS];
	volatile long audio_encodes;
	uint8_t audio_payload[4];
};

static struct harness g_harness;

static void harness_init(void)
{
	memset(&g_harness, 0, sizeof(g_harness));
	rendezvous_init(&g_harness.encode_rv);
	rendezvous_init(&g_harness.deliver_rv);
	for (int i = 0; i < MAX_SLOTS; i++) {
		memset(g_harness.enc[i].payload, (int)(0x30 + i), sizeof(g_harness.enc[i].payload));
		g_harness.out[i].monotonic_ok = true;
	}
	memset(g_harness.audio_payload, 0xA5, sizeof(g_harness.audio_payload));
}

static void harness_destroy(void)
{
	rendezvous_destroy(&g_harness.deliver_rv);
	rendezvous_destroy(&g_harness.encode_rv);
}

/* ------------------------------------------------------------------------- */
/* Mock texture encoder, audio encoder, and outputs */

struct tex_enc_data {
	int slot;
};

struct test_out_data {
	obs_output_t *output;
	int slot;
	volatile bool active;
};

static const char *mock_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "test_gpu_par";
}

static void *tex_enc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(encoder);
	struct tex_enc_data *d = bzalloc(sizeof(*d));
	d->slot = settings ? (int)obs_data_get_int(settings, "slot") : 0;
	return d;
}

static void tex_enc_destroy(void *data)
{
	bfree(data);
}

static bool tex_enc_encode2(void *data, struct encoder_texture *texture, int64_t pts, uint64_t lock_key,
			    uint64_t *next_key, struct encoder_packet *packet, bool *received)
{
	struct tex_enc_data *d = data;
	int slot = d->slot;
	struct enc_slot_state *st = &g_harness.enc[slot];

	UNUSED_PARAMETER(texture);

	rendezvous_enter(&g_harness.encode_rv, slot);

	if (os_atomic_load_bool(&st->fail_armed)) {
		os_atomic_inc_long(&st->failed_calls);
		if (os_atomic_load_bool(&st->revert_next_key_on_fail) && next_key)
			*next_key = lock_key;
		*received = false;
		return false;
	}

	os_atomic_inc_long(&st->encodes);
	packet->data = st->payload;
	packet->size = sizeof(st->payload);
	packet->pts = pts;
	packet->dts = pts;
	packet->type = OBS_ENCODER_VIDEO;
	packet->keyframe = true;
	*received = true;
	return true;
}

static void *aenc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void aenc_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool aenc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	os_atomic_inc_long(&g_harness.audio_encodes);
	packet->data = g_harness.audio_payload;
	packet->size = sizeof(g_harness.audio_payload);
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->type = OBS_ENCODER_AUDIO;
	*received = true;
	return true;
}

static size_t aenc_frame_size(void *data)
{
	UNUSED_PARAMETER(data);
	return 1024;
}

static void *out_create(obs_data_t *settings, obs_output_t *output)
{
	struct test_out_data *d = bzalloc(sizeof(*d));
	d->output = output;
	d->slot = settings ? (int)obs_data_get_int(settings, "slot") : 0;
	return d;
}

static void out_destroy(void *data)
{
	bfree(data);
}

static bool out_start(void *data)
{
	struct test_out_data *d = data;
	if (!obs_output_can_begin_data_capture(d->output, 0))
		return false;
	if (!obs_output_initialize_encoders(d->output, 0))
		return false;
	os_atomic_set_bool(&d->active, true);
	return obs_output_begin_data_capture(d->output, 0);
}

static void out_stop(void *data, uint64_t ts)
{
	struct test_out_data *d = data;
	if (ts && os_atomic_exchange_bool(&d->active, false))
		obs_output_end_data_capture(d->output);
}

static void update_atomic_max(volatile long *max_val, long candidate)
{
	long cur = os_atomic_load_long(max_val);
	while (candidate > cur && !os_atomic_compare_exchange_long(max_val, &cur, candidate))
		;
}

static void out_packet(void *data, struct encoder_packet *packet)
{
	struct test_out_data *d = data;
	int slot = d->slot;
	struct out_slot_state *st = &g_harness.out[slot];

	if (!packet) {
		os_atomic_inc_long(&st->null_packets);
		if (os_atomic_exchange_bool(&d->active, false))
			obs_output_signal_stop(d->output, OBS_OUTPUT_ENCODE_ERROR);
		return;
	}

	long now = os_atomic_inc_long(&st->concurrent_now);
	update_atomic_max(&st->concurrent_max, now);

	if (st->hold_in_callback)
		os_sleep_ms(5);

	rendezvous_enter(&g_harness.deliver_rv, slot);

	if (packet->type == OBS_ENCODER_VIDEO) {
		if (st->has_pts && packet->pts < st->last_pts)
			st->monotonic_ok = false;
		st->last_pts = packet->pts;
		st->has_pts = true;
	}
	os_atomic_inc_long(&st->packets);
	os_atomic_dec_long(&st->concurrent_now);
}

static void register_types(void)
{
	struct obs_encoder_info tex = {
		.id = TEX_VENC_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = mock_name,
		.create = tex_enc_create,
		.destroy = tex_enc_destroy,
		.encode_texture2 = tex_enc_encode2,
		.caps = OBS_ENCODER_CAP_PASS_TEXTURE,
	};
	obs_register_encoder(&tex);

	struct obs_encoder_info aenc = {
		.id = AENC_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = mock_name,
		.create = aenc_create,
		.destroy = aenc_destroy,
		.encode = aenc_encode,
		.get_frame_size = aenc_frame_size,
	};
	obs_register_encoder(&aenc);

	struct obs_output_info video_out = {
		.id = VIDEO_OUT_ID,
		.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
		.get_name = mock_name,
		.create = out_create,
		.destroy = out_destroy,
		.start = out_start,
		.stop = out_stop,
		.encoded_packet = out_packet,
	};
	obs_register_output(&video_out);

	struct obs_output_info multi_video_out = {
		.id = MULTI_VIDEO_OUT_ID,
		.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK_VIDEO,
		.get_name = mock_name,
		.create = out_create,
		.destroy = out_destroy,
		.start = out_start,
		.stop = out_stop,
		.encoded_packet = out_packet,
	};
	obs_register_output(&multi_video_out);

	struct obs_output_info av_out = {
		.id = AV_OUT_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED,
		.get_name = mock_name,
		.create = out_create,
		.destroy = out_destroy,
		.start = out_start,
		.stop = out_stop,
		.encoded_packet = out_packet,
	};
	obs_register_output(&av_out);

	struct obs_output_info multi_av_out = {
		.id = MULTI_AV_OUT_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK_VIDEO,
		.get_name = mock_name,
		.create = out_create,
		.destroy = out_destroy,
		.start = out_start,
		.stop = out_stop,
		.encoded_packet = out_packet,
	};
	obs_register_output(&multi_av_out);
}

static bool startup_obs_video(void)
{
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return false;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 60,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.adapter = 0,
		.gpu_conversion = true,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	assert_int_equal(obs_reset_video(&ovi), OBS_VIDEO_SUCCESS);
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	assert_true(obs_reset_audio(&oai));
	register_types();
	return true;
}

static obs_encoder_t *create_slot_tex_encoder(int slot, const char *name)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "slot", slot);
	obs_encoder_t *enc = obs_video_encoder_create(TEX_VENC_ID, name, settings, NULL);
	obs_data_release(settings);
	assert_non_null(enc);
	obs_encoder_set_video(enc, obs_get_video());
	return enc;
}

static obs_output_t *create_slot_output(const char *id, int slot, const char *name)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "slot", slot);
	obs_output_t *out = obs_output_create(id, name, settings, NULL);
	obs_data_release(settings);
	assert_non_null(out);
	return out;
}

static bool wait_counter_at_least(volatile long *counter, long min_val)
{
	for (int i = 0; i < TIMEOUT_MS / 10; i++) {
		if (os_atomic_load_long(counter) >= min_val)
			return true;
		os_sleep_ms(10);
	}
	return false;
}

static bool wait_output_inactive(obs_output_t *out)
{
	for (int i = 0; i < TIMEOUT_MS / 10; i++) {
		if (!obs_output_active(out))
			return true;
		os_sleep_ms(10);
	}
	return !obs_output_active(out);
}

static void stop_and_wait(obs_output_t *out)
{
	if (obs_output_active(out))
		obs_output_stop(out);
	assert_true(wait_output_inactive(out));
}

/* ------------------------------------------------------------------------- */
/* Test 1: 3 disjoint texture encoders run encode_texture2 + delivery in parallel */

static void multi_encoder_encode_and_delivery_run_in_parallel(void **state)
{
	UNUSED_PARAMETER(state);
	harness_init();
	if (!startup_obs_video()) {
		harness_destroy();
		skip();
	}

	obs_encoder_t *venc[3] = {0};
	obs_output_t *out[3] = {0};
	const char *vnames[3] = {"venc0", "venc1", "venc2"};
	const char *onames[3] = {"out0", "out1", "out2"};
	bool started_all = true;

	for (int i = 0; i < 3; i++) {
		venc[i] = create_slot_tex_encoder(i, vnames[i]);
		out[i] = create_slot_output(VIDEO_OUT_ID, i, onames[i]);
		obs_output_set_video_encoder(out[i], venc[i]);
		if (!obs_output_start(out[i])) {
			started_all = false;
			break;
		}
	}

	bool warmup_ok = started_all;
	for (int i = 0; i < 3 && warmup_ok; i++)
		warmup_ok = wait_counter_at_least(&g_harness.enc[i].encodes, 2);

	int encode_max = 0;
	bool encode_reached = false;
	int deliver_max = 0;
	bool deliver_reached = false;

	if (warmup_ok) {
		rendezvous_run(&g_harness.encode_rv, 3, &encode_max, &encode_reached);

		rendezvous_run(&g_harness.deliver_rv, 3, &deliver_max, &deliver_reached);
	}

	for (int i = 0; i < 3; i++) {
		if (out[i])
			stop_and_wait(out[i]);
	}
	for (int i = 0; i < 3; i++) {
		obs_output_release(out[i]);
		obs_encoder_release(venc[i]);
	}
	obs_shutdown();

	bool monotonic_all = g_harness.out[0].monotonic_ok && g_harness.out[1].monotonic_ok &&
			     g_harness.out[2].monotonic_ok;
	long pkt0 = os_atomic_load_long(&g_harness.out[0].packets);
	long pkt1 = os_atomic_load_long(&g_harness.out[1].packets);
	long pkt2 = os_atomic_load_long(&g_harness.out[2].packets);

	harness_destroy();

	if (!started_all || !warmup_ok) {
		fprintf(stderr, "skipped: core video mix has no texture encode path\n");
		skip();
	}

	if (!encode_reached || encode_max != 3) {
		fprintf(stderr, "encode_texture2 did not execute concurrently: reached=%d max_active=%d (expected 3)\n",
			encode_reached ? 1 : 0, encode_max);
		fail();
	}
	if (!deliver_reached || deliver_max != 3) {
		fprintf(stderr,
			"disjoint output delivery did not execute concurrently: reached=%d max_active=%d (expected 3)\n",
			deliver_reached ? 1 : 0, deliver_max);
		fail();
	}
	assert_true(monotonic_all);
	assert_true(pkt0 >= 2);
	assert_true(pkt1 >= 2);
	assert_true(pkt2 >= 2);
}

/* ------------------------------------------------------------------------- */
/* Test 2: Shared non-interleaved output encodes in parallel, delivers serially */

static void multi_encoder_shared_non_interleaved_output_serializes_delivery(void **state)
{
	UNUSED_PARAMETER(state);
	harness_init();
	if (!startup_obs_video()) {
		harness_destroy();
		skip();
	}

	g_harness.out[0].hold_in_callback = true;

	obs_encoder_t *venc[2] = {
		create_slot_tex_encoder(0, "shared_v0"),
		create_slot_tex_encoder(1, "shared_v1"),
	};
	obs_output_t *out = create_slot_output(MULTI_VIDEO_OUT_ID, 0, "shared_video_out");
	obs_output_set_video_encoder2(out, venc[0], 0);
	obs_output_set_video_encoder2(out, venc[1], 1);

	bool started = obs_output_start(out);
	bool warmup_ok = started && wait_counter_at_least(&g_harness.enc[0].encodes, 2) &&
			 wait_counter_at_least(&g_harness.enc[1].encodes, 2);

	int encode_max = 0;
	bool encode_reached = false;
	bool got_more = false;
	if (warmup_ok) {
		rendezvous_run(&g_harness.encode_rv, 2, &encode_max, &encode_reached);
		long base_pkts = os_atomic_load_long(&g_harness.out[0].packets);
		got_more = wait_counter_at_least(&g_harness.out[0].packets, base_pkts + 6);
	}

	stop_and_wait(out);
	obs_output_release(out);
	obs_encoder_release(venc[1]);
	obs_encoder_release(venc[0]);
	obs_shutdown();

	long cb_max = os_atomic_load_long(&g_harness.out[0].concurrent_max);
	harness_destroy();

	if (!started || !warmup_ok) {
		fprintf(stderr, "skipped: core video mix has no texture encode path\n");
		skip();
	}

	assert_true(encode_reached);
	assert_int_equal(encode_max, 2);
	assert_true(got_more);
	if (cb_max != 1) {
		fprintf(stderr, "shared non-interleaved output callback ran concurrently: max=%ld (expected 1)\n",
			cb_max);
		fail();
	}
}

/* ------------------------------------------------------------------------- */
/* Test 3: Concurrent encode failure stops outputs cleanly and pool recovers */

static void multi_encoder_concurrent_error_stop_and_recovery(void **state)
{
	UNUSED_PARAMETER(state);
	harness_init();
	if (!startup_obs_video()) {
		harness_destroy();
		skip();
	}

	/* Shared multitrack AV output (2 texture video encoders + 1 audio) plus
	 * a third independent AV output (1 texture video encoder + 1 audio). */
	obs_encoder_t *v0 = create_slot_tex_encoder(0, "err_v0");
	obs_encoder_t *v1 = create_slot_tex_encoder(1, "err_v1");
	obs_encoder_t *v2 = create_slot_tex_encoder(2, "err_v2");
	obs_encoder_t *a0 = obs_audio_encoder_create(AENC_ID, "err_a0", NULL, 0, NULL);
	obs_encoder_t *a1 = obs_audio_encoder_create(AENC_ID, "err_a1", NULL, 0, NULL);
	assert_non_null(a0);
	assert_non_null(a1);
	obs_encoder_set_audio(a0, obs_get_audio());
	obs_encoder_set_audio(a1, obs_get_audio());

	obs_output_t *shared_av = create_slot_output(MULTI_AV_OUT_ID, 0, "err_shared_av");
	obs_output_set_video_encoder2(shared_av, v0, 0);
	obs_output_set_video_encoder2(shared_av, v1, 1);
	obs_output_set_audio_encoder(shared_av, a0, 0);

	obs_output_t *solo_av = create_slot_output(AV_OUT_ID, 1, "err_solo_av");
	obs_output_set_video_encoder(solo_av, v2);
	obs_output_set_audio_encoder(solo_av, a1, 0);

	bool started = obs_output_start(shared_av) && obs_output_start(solo_av);
	bool warmup_ok = started && wait_counter_at_least(&g_harness.enc[0].encodes, 2) &&
			 wait_counter_at_least(&g_harness.enc[1].encodes, 2) &&
			 wait_counter_at_least(&g_harness.enc[2].encodes, 2);

	bool stopped_shared = false;
	bool stopped_solo = false;
	bool recovered = false;

	if (warmup_ok) {
		/* Arm simultaneous failures on all 3 encoders (including early
		 * *next_key = lock_key failure on slot 0). */
		os_atomic_set_bool(&g_harness.enc[0].revert_next_key_on_fail, true);
		os_atomic_set_bool(&g_harness.enc[0].fail_armed, true);
		os_atomic_set_bool(&g_harness.enc[1].fail_armed, true);
		os_atomic_set_bool(&g_harness.enc[2].fail_armed, true);

		stopped_shared = wait_output_inactive(shared_av);
		stopped_solo = wait_output_inactive(solo_av);
	} else {
		stop_and_wait(shared_av);
		stop_and_wait(solo_av);
	}

	obs_output_release(solo_av);
	obs_output_release(shared_av);
	obs_encoder_release(a1);
	obs_encoder_release(a0);
	obs_encoder_release(v2);
	obs_encoder_release(v1);
	obs_encoder_release(v0);

	if (warmup_ok && stopped_shared && stopped_solo) {
		/* Verify a fresh texture encoder starts and produces frames cleanly. */
		obs_encoder_t *v_fresh = create_slot_tex_encoder(3, "recover_v");
		obs_output_t *out_fresh = create_slot_output(VIDEO_OUT_ID, 3, "recover_out");
		obs_output_set_video_encoder(out_fresh, v_fresh);
		if (obs_output_start(out_fresh)) {
			recovered = wait_counter_at_least(&g_harness.enc[3].encodes, 2);
			stop_and_wait(out_fresh);
		}
		obs_output_release(out_fresh);
		obs_encoder_release(v_fresh);
	}

	obs_shutdown();
	harness_destroy();

	if (!started || !warmup_ok) {
		fprintf(stderr, "skipped: core video mix has no texture encode path\n");
		skip();
	}

	assert_true(stopped_shared);
	assert_true(stopped_solo);
	assert_true(recovered);
}

/* ------------------------------------------------------------------------- */
/* Test 4: Dynamic start/stop churn of secondary encoders with divisor skip */

static void multi_encoder_dynamic_start_stop_churn(void **state)
{
	UNUSED_PARAMETER(state);
	harness_init();
	if (!startup_obs_video()) {
		harness_destroy();
		skip();
	}

	obs_encoder_t *v0 = create_slot_tex_encoder(0, "churn_v0");
	obs_output_t *out0 = create_slot_output(VIDEO_OUT_ID, 0, "churn_out0");
	obs_output_set_video_encoder(out0, v0);

	bool started0 = obs_output_start(out0);
	bool warmup0 = started0 && wait_counter_at_least(&g_harness.enc[0].encodes, 2);

	bool churn_ok = warmup0;
	for (int cycle = 0; cycle < 4 && churn_ok; cycle++) {
		obs_encoder_t *v1 = create_slot_tex_encoder(1, "churn_v1");
		obs_encoder_t *v2 = create_slot_tex_encoder(2, "churn_v2");
		obs_encoder_set_frame_rate_divisor(v2, 2);

		obs_output_t *out1 = create_slot_output(VIDEO_OUT_ID, 1, "churn_out1");
		obs_output_t *out2 = create_slot_output(VIDEO_OUT_ID, 2, "churn_out2");
		obs_output_set_video_encoder(out1, v1);
		obs_output_set_video_encoder(out2, v2);

		long b0 = os_atomic_load_long(&g_harness.enc[0].encodes);
		long b1 = os_atomic_load_long(&g_harness.enc[1].encodes);
		long b2 = os_atomic_load_long(&g_harness.enc[2].encodes);

		if (!obs_output_start(out1) || !obs_output_start(out2)) {
			churn_ok = false;
		} else {
			churn_ok = wait_counter_at_least(&g_harness.enc[0].encodes, b0 + 2) &&
				   wait_counter_at_least(&g_harness.enc[1].encodes, b1 + 2) &&
				   wait_counter_at_least(&g_harness.enc[2].encodes, b2 + 1);
		}

		stop_and_wait(out2);
		stop_and_wait(out1);
		obs_output_release(out2);
		obs_output_release(out1);
		obs_encoder_release(v2);
		obs_encoder_release(v1);
	}

	stop_and_wait(out0);
	obs_output_release(out0);
	obs_encoder_release(v0);
	obs_shutdown();
	harness_destroy();

	if (!started0 || !warmup0) {
		fprintf(stderr, "skipped: core video mix has no texture encode path\n");
		skip();
	}
	assert_true(churn_ok);
}

/* ------------------------------------------------------------------------- */
/* Test 5: sustained drops while older frames are emitted */

/* Accepts one input in DROP_PERIOD, and emits it two calls later, on a call
 * that discards its own input. */
#define DROP_PERIOD 4
#define DROP_FRAMES 120

static struct {
	obs_encoder_t *encoder;
	volatile long calls;
	volatile long max_times;
	volatile long same_key;
	volatile long untimed;
	int64_t queued_pts;
	uint8_t payload[4];
} g_drop;

static void *drop_enc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	g_drop.encoder = encoder;
	return &g_drop;
}

static void drop_enc_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool drop_enc_encode2(void *data, struct encoder_texture *texture, int64_t pts, uint64_t lock_key,
			     uint64_t *next_key, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(texture);

	const long step = (os_atomic_inc_long(&g_drop.calls) - 1) % DROP_PERIOD;

	/* This thread also appends to the array and removes from it, so the
	 * reads cannot race. */
	const struct encoder_packet_time *times = g_drop.encoder->encoder_packet_times.array;
	const size_t num_times = g_drop.encoder->encoder_packet_times.num;
	update_atomic_max(&g_drop.max_times, (long)num_times);
	/* The accepted input waits with its timing until its packet, sent
	 * after step 2, takes the entry out by PTS. */
	const bool waiting = step == 1 || step == 2;
	if (waiting ? !num_times || times[0].pts != g_drop.queued_pts || !times[0].ferc : num_times != 0)
		os_atomic_inc_long(&g_drop.untimed);

	/* Equal keys would make an accepted input look discarded. */
	if (*next_key == lock_key)
		os_atomic_inc_long(&g_drop.same_key);

	if (step == 0)
		g_drop.queued_pts = pts;
	else
		*next_key = lock_key;

	*received = step == 2;
	if (*received) {
		packet->data = g_drop.payload;
		packet->size = sizeof(g_drop.payload);
		packet->pts = g_drop.queued_pts;
		packet->dts = g_drop.queued_pts;
		packet->type = OBS_ENCODER_VIDEO;
		packet->keyframe = true;
	}
	return true;
}

static void sustained_drops_keep_packet_times_bounded(void **state)
{
	UNUSED_PARAMETER(state);
	harness_init();
	memset(&g_drop, 0, sizeof(g_drop));
	if (!startup_obs_video()) {
		harness_destroy();
		skip();
	}

	struct obs_encoder_info info = {
		.id = "test_gpu_par_drop_venc",
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = mock_name,
		.create = drop_enc_create,
		.destroy = drop_enc_destroy,
		.encode_texture2 = drop_enc_encode2,
		.caps = OBS_ENCODER_CAP_PASS_TEXTURE,
	};
	obs_register_encoder(&info);

	obs_encoder_t *venc = obs_video_encoder_create(info.id, "drop_v", NULL, NULL);
	assert_non_null(venc);
	obs_encoder_set_video(venc, obs_get_video());
	obs_output_t *out = create_slot_output(VIDEO_OUT_ID, 0, "drop_out");
	obs_output_set_video_encoder(out, venc);

	bool started = obs_output_start(out);
	bool ran = started && wait_counter_at_least(&g_drop.calls, DROP_FRAMES);

	stop_and_wait(out);
	obs_output_release(out);
	obs_encoder_release(venc);
	obs_shutdown();
	harness_destroy();

	if (!started || !os_atomic_load_long(&g_drop.calls)) {
		fprintf(stderr, "skipped: core video mix has no texture encode path\n");
		skip();
	}
	assert_true(ran);
	assert_true(os_atomic_load_long(&g_harness.out[0].packets) >= DROP_FRAMES / DROP_PERIOD - 1);
	assert_int_equal(os_atomic_load_long(&g_drop.untimed), 0);
	assert_int_equal(os_atomic_load_long(&g_drop.same_key), 0);
	/* Only the queued frame waits for its packet. */
	assert_int_equal(os_atomic_load_long(&g_drop.max_times), 1);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(multi_encoder_encode_and_delivery_run_in_parallel),
		cmocka_unit_test(multi_encoder_shared_non_interleaved_output_serializes_delivery),
		cmocka_unit_test(multi_encoder_concurrent_error_stop_and_recovery),
		cmocka_unit_test(multi_encoder_dynamic_start_stop_churn),
		cmocka_unit_test(sustained_drops_keep_packet_times_bounded),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
