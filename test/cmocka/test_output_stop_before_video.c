/* A short recording is not lost (obs-rust/obs-studio#8296).
 *
 * An encoder with a lookahead holds back many frames: SVT-AV1 gives out its
 * first packet after about 2.5 s at 30 fps. An output that is stopped before
 * that has got no packet. libobs ended it at once then (#3739, for encoders
 * that never give out a packet), and the recording left no file.
 *
 * A normal stop now waits for the video when nothing else is missing. The
 * test runs an output that stops like ffmpeg_muxer, with a video encoder that
 * holds back a number of frames. The guards: a forced stop still ends at
 * once, and an output whose video never comes can be destroyed.
 * test_output_stop_without_packets.c has the case of audio that never
 * comes. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define VENC_ID "test_lookahead_venc"
#define AENC_ID "test_lookahead_aenc"
#define OUTPUT_ID "test_lookahead_output"
#define VIDEO_OUTPUT_ID "test_lookahead_video_output"
#define FPS 30
#define RECORD_MS 500
/* 1.5 s: longer than the recording */
#define LOOKAHEAD 45
#define NEVER 1000000

static uint8_t packet_byte;
static volatile long held_back;
static volatile long venc_frames;

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

static const char *get_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "lookahead test";
}

/* ------------------------------------------------------------------------- */
/* encoders */

static void *enc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void enc_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

/* Gives out frame n when it gets frame n + held_back. */
static bool venc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	const long hold = os_atomic_load_long(&held_back);
	*received = os_atomic_inc_long(&venc_frames) > hold;
	if (*received) {
		packet->data = &packet_byte;
		packet->size = 1;
		packet->pts = frame->pts - hold;
		packet->dts = packet->pts;
		packet->type = OBS_ENCODER_VIDEO;
		packet->keyframe = true;
	}
	return true;
}

static bool aenc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	packet->data = &packet_byte;
	packet->size = 1;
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

/* ------------------------------------------------------------------------- */
/* an output that stops like ffmpeg_muxer: with the first packet at or after
 * the stop time */

struct muxer {
	obs_output_t *output;
	volatile bool active;
	volatile bool stopping;
	int64_t stop_usec;
};

static volatile long video_packets;
static volatile long audio_packets;

static void *mux_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	struct muxer *mux = bzalloc(sizeof(*mux));
	mux->output = output;
	return mux;
}

static void mux_destroy(void *data)
{
	bfree(data);
}

static bool mux_start(void *data)
{
	struct muxer *mux = data;
	if (!obs_output_can_begin_data_capture(mux->output, 0) || !obs_output_initialize_encoders(mux->output, 0))
		return false;
	os_atomic_set_bool(&mux->active, true);
	return obs_output_begin_data_capture(mux->output, 0);
}

static void mux_stop(void *data, uint64_t ts)
{
	struct muxer *mux = data;
	mux->stop_usec = (int64_t)(ts / 1000);
	os_atomic_set_bool(&mux->stopping, true);
}

static void mux_packet(void *data, struct encoder_packet *packet)
{
	struct muxer *mux = data;
	if (!packet || !os_atomic_load_bool(&mux->active))
		return;
	if (os_atomic_load_bool(&mux->stopping) && packet->sys_dts_usec >= mux->stop_usec) {
		os_atomic_set_bool(&mux->active, false);
		obs_output_end_data_capture(mux->output);
		return;
	}
	os_atomic_inc_long(packet->type == OBS_ENCODER_VIDEO ? &video_packets : &audio_packets);
}

static void register_types(void)
{
	struct obs_encoder_info venc = {
		.id = VENC_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = get_name,
		.create = enc_create,
		.destroy = enc_destroy,
		.encode = venc_encode,
	};
	obs_register_encoder(&venc);

	struct obs_encoder_info aenc = {
		.id = AENC_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = get_name,
		.create = enc_create,
		.destroy = enc_destroy,
		.encode = aenc_encode,
		.get_frame_size = aenc_frame_size,
	};
	obs_register_encoder(&aenc);

	struct obs_output_info output = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED,
		.get_name = get_name,
		.create = mux_create,
		.destroy = mux_destroy,
		.start = mux_start,
		.stop = mux_stop,
		.encoded_packet = mux_packet,
	};
	obs_register_output(&output);
	output.id = VIDEO_OUTPUT_ID;
	output.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED;
	obs_register_output(&output);
}

/* ------------------------------------------------------------------------- */
/* cases */

static obs_output_t *start_recording(bool audio, long hold)
{
	os_atomic_set_long(&held_back, hold);
	os_atomic_set_long(&venc_frames, 0);
	os_atomic_set_long(&video_packets, 0);
	os_atomic_set_long(&audio_packets, 0);

	obs_output_t *output = obs_output_create(audio ? OUTPUT_ID : VIDEO_OUTPUT_ID, "recording", NULL, NULL);
	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "video", NULL, NULL);
	assert_non_null(output);
	assert_non_null(venc);
	obs_encoder_set_video(venc, obs_get_video());
	obs_output_set_video_encoder(output, venc);
	obs_encoder_release(venc); /* the output keeps it */
	if (audio) {
		obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "audio", NULL, 0, NULL);
		assert_non_null(aenc);
		obs_encoder_set_audio(aenc, obs_get_audio());
		obs_output_set_audio_encoder(output, aenc, 0);
		obs_encoder_release(aenc);
	}
	assert_true(obs_output_start(output));
	os_sleep_ms(RECORD_MS);
	assert_int_equal(os_atomic_load_long(&video_packets), 0);
	return output;
}

static int wait_inactive(obs_output_t *output, int timeout_ms)
{
	const uint64_t start = os_gettime_ns();
	while (obs_output_active(output) && (os_gettime_ns() - start) / 1000000 < (uint64_t)timeout_ms)
		os_sleep_ms(5);
	return (int)((os_gettime_ns() - start) / 1000000);
}

/* The recording has the frames of its half second. */
static void check_recording(bool audio)
{
	obs_output_t *output = start_recording(audio, LOOKAHEAD);
	obs_output_stop(output);
	const int waited = wait_inactive(output, 10000);
	const bool active = obs_output_active(output);
	const long video = os_atomic_load_long(&video_packets);
	const long sound = os_atomic_load_long(&audio_packets);
	obs_output_release(output);
	fprintf(stderr, "stopped after %d ms, with %ld frames and %ld audio packets\n", waited, video, sound);

	assert_false(active);
	/* 15 frames; a slow machine starts late and draws fewer */
	assert_true(video >= RECORD_MS * FPS / 1000 / 2);
	assert_true(video <= RECORD_MS * FPS / 1000 + 10);
	if (audio)
		assert_true(sound > 0);
}

static void short_recording_has_its_frames(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	check_recording(true);
}

static void short_recording_without_audio_has_its_frames(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	check_recording(false);
}

static void forced_stop_does_not_wait(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	obs_output_t *output = start_recording(true, NEVER);
	obs_output_force_stop(output);
	(void)wait_inactive(output, 5000);
	assert_false(obs_output_active(output));
	obs_output_release(output);
}

/* A user stops, sees nothing happen, and stops again by force. */
static void forced_stop_ends_a_waiting_stop(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	obs_output_t *output = start_recording(true, NEVER);
	obs_output_stop(output);
	os_sleep_ms(200);
	const bool waited = obs_output_active(output);
	if (waited)
		obs_output_force_stop(output);
	(void)wait_inactive(output, 5000);
	assert_false(obs_output_active(output));
	obs_output_release(output);
	assert_true(waited);
}

/* OBS exits while a stop still waits: the release must return. */
static void waiting_output_can_be_destroyed(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();
	obs_output_t *output = start_recording(true, NEVER);
	obs_output_stop(output);
	os_sleep_ms(200);
	obs_output_release(output);
	assert_int_equal(os_atomic_load_long(&video_packets), 0);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	alarm(50); /* a release that never returns */
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = FPS,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_startup("en-US", NULL, NULL) || obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS || !obs_reset_audio(&oai))
		return -1;
	register_types();
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (have_display())
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(short_recording_has_its_frames),
		cmocka_unit_test(short_recording_without_audio_has_its_frames),
		cmocka_unit_test(forced_stop_does_not_wait),
		cmocka_unit_test(forced_stop_ends_a_waiting_stop),
		cmocka_unit_test(waiting_output_can_be_destroyed),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
