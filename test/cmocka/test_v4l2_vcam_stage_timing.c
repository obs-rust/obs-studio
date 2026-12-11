/* linux-v4l2: Tier 2 cmocka tests for per-stage Virtual Camera timing
 * instrumentation (sync hold, v4l2 write duration, lead_ns, reset) and
 * low-latency bounded sync hold during audio buffering spikes (#4119).
 * Kept separate from test_v4l2_vcam_audio.c so existing C tests stay
 * untouched. */

#define _GNU_SOURCE

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include "plugins/linux-v4l2/v4l2-output.c.h"

#define TEST_FRAME_BYTES 64u
#define TEST_MS(ms) ((uint64_t)(ms) * 1000000ULL)

static struct virtualcam_data *make_stage_vcam(int dev[2], int mic[2], bool low_latency)
{
	assert_int_equal(pipe2(dev, O_NONBLOCK | O_CLOEXEC), 0);
	assert_int_equal(pipe2(mic, O_NONBLOCK | O_CLOEXEC), 0);
	int sz = fcntl(mic[1], F_SETPIPE_SZ, 1 << 16);
	assert_true(sz >= 1 << 16);

	obs_data_t *settings = obs_data_create();
	obs_data_set_bool(settings, "low_latency_sync", low_latency);
	struct virtualcam_data *vcam = virtualcam_create(settings, NULL);
	obs_data_release(settings);

	vcam->device = dev[1];
	vcam->frame_size = TEST_FRAME_BYTES;
	vcam->mic_fifo = mic[1];
	vcam->mic_pipe_size = (size_t)sz;
	vcam->mic_rate = 48000;
	vcam->mic_lead_ns = TEST_MS(42);
	return vcam;
}

static void destroy_stage_vcam(struct virtualcam_data *vcam, int dev[2], int mic[2])
{
	virtualcam_destroy(vcam);
	close(dev[0]);
	close(mic[0]);
}

static void push_video_frame(struct virtualcam_data *vcam, uint64_t ts)
{
	uint8_t px[TEST_FRAME_BYTES] = {0};
	struct video_data frame = {0};
	frame.data[0] = px;
	frame.timestamp = ts;
	virtual_video(vcam, &frame);
}

static void push_audio_chunk(struct virtualcam_data *vcam, uint64_t ts, uint32_t frames)
{
	static float samples[1024 * 2];
	struct audio_data audio = {0};
	audio.data[0] = (uint8_t *)samples;
	audio.frames = frames;
	audio.timestamp = ts;
	virtual_audio(vcam, &audio);
}

static void stage_timing_tracks_sync_hold_write_and_lead(void **state)
{
	(void)state;
	int dev[2], mic[2];
	struct virtualcam_data *vcam = make_stage_vcam(dev, mic, false);

	push_video_frame(vcam, TEST_MS(1000));
	os_sleep_ms(5);
	push_audio_chunk(vcam, TEST_MS(1000), 1024);
	push_audio_chunk(vcam, TEST_MS(1022), 1024);
	push_audio_chunk(vcam, TEST_MS(1044), 1024);

	calldata_t cd = {0};
	virtualcam_stats_proc(vcam, &cd);
	assert_int_equal(calldata_int(&cd, "vcam_frames"), 1);
	assert_true(calldata_int(&cd, "vcam_sync_hold_max_ns") >= (long long)TEST_MS(2));
	assert_true(calldata_int(&cd, "vcam_write_max_ns") >= 0);
	assert_int_equal(calldata_int(&cd, "vcam_lead_ns"), (long long)TEST_MS(42));
	assert_int_equal(calldata_int(&cd, "vcam_sync_queue_len"), 0);
	calldata_free(&cd);

	/* Reset clears per-stage timing bounds. */
	calldata_t reset_cd = {0};
	virtualcam_stats_reset_proc(vcam, &reset_cd);
	calldata_free(&reset_cd);
	assert_int_equal(vcam->stats_sync_hold_measured, 0);
	assert_int_equal(vcam->stats_write_measured, 0);
	assert_int_equal(vcam->stats_sync_trimmed, 0);

	destroy_stage_vcam(vcam, dev, mic);
}

static void low_latency_sync_caps_held_video_queue_on_audio_spike(void **state)
{
	(void)state;
	int dev[2], mic[2];
	struct virtualcam_data *vcam = make_stage_vcam(dev, mic, true);

	/* Simulate audio stalled by a large buffering spike: with low_latency_sync
	 * enabled, held video queue never grows past 4 frames. */
	for (int i = 0; i < 10; i++) {
		push_video_frame(vcam, TEST_MS(1000) + TEST_MS(i * 33));
	}

	calldata_t cd = {0};
	virtualcam_stats_proc(vcam, &cd);
	assert_int_equal(calldata_int(&cd, "vcam_sync_queue_len"), 4);
	assert_int_equal(calldata_int(&cd, "vcam_sync_trimmed"), 6);
	assert_int_equal(calldata_int(&cd, "vcam_frames"), 6);
	calldata_free(&cd);

	destroy_stage_vcam(vcam, dev, mic);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(stage_timing_tracks_sync_hold_write_and_lead),
		cmocka_unit_test(low_latency_sync_caps_held_video_queue_on_audio_spike),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
