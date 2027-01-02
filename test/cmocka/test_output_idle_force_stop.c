/* A forced stop of an output that is not running does not break it
 * (obs-rust/obs-studio#8298).
 *
 * Every stop resets the output's stopping event, and the end of the data
 * capture signals it again. An output that does not run has no such end, and
 * one that stops like ffmpeg_muxer, with its next packet, does not signal it
 * either: the next obs_output_start() and the release of the output waited
 * for the event forever.
 *
 * On hybrid libobs only: the C reference keeps the original, which hangs.
 *
 * An alarm ends the test if one of them does not return. */

#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define VENC_ID "test_idle_stop_venc"
#define AENC_ID "test_idle_stop_aenc"
#define OUTPUT_ID "test_idle_stop_output"
#define FPS 30

static uint8_t packet_byte;

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

static bool c_reference(void)
{
	Dl_info info;
	if (!dladdr((void *)(uintptr_t)obs_startup, &info) || !info.dli_fname)
		return false;
	return strstr(info.dli_fname, "obs-c-reference") != NULL;
}

static const char *get_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "idle stop test";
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

static bool venc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	packet->data = &packet_byte;
	packet->size = 1;
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->type = OBS_ENCODER_VIDEO;
	packet->keyframe = true;
	*received = true;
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

static volatile long packets;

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
	os_atomic_set_bool(&mux->stopping, false);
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
	os_atomic_inc_long(&packets);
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
}

/* ------------------------------------------------------------------------- */
/* cases */

static obs_output_t *create_output(void)
{
	obs_output_t *output = obs_output_create(OUTPUT_ID, "recording", NULL, NULL);
	obs_encoder_t *venc = obs_video_encoder_create(VENC_ID, "video", NULL, NULL);
	obs_encoder_t *aenc = obs_audio_encoder_create(AENC_ID, "audio", NULL, 0, NULL);
	assert_non_null(output);
	assert_non_null(venc);
	assert_non_null(aenc);
	obs_encoder_set_video(venc, obs_get_video());
	obs_encoder_set_audio(aenc, obs_get_audio());
	obs_output_set_video_encoder(output, venc);
	obs_output_set_audio_encoder(output, aenc, 0);
	obs_encoder_release(venc); /* the output keeps them */
	obs_encoder_release(aenc);
	return output;
}

/* Starts the output, waits for packets and stops it. */
static void record(obs_output_t *output)
{
	os_atomic_set_long(&packets, 0);
	assert_true(obs_output_start(output));
	for (int i = 0; i < 500 && os_atomic_load_long(&packets) < 10; i++)
		os_sleep_ms(10);
	assert_true(os_atomic_load_long(&packets) >= 10);
	obs_output_stop(output);
	for (int i = 0; i < 500 && obs_output_active(output); i++)
		os_sleep_ms(10);
	assert_false(obs_output_active(output));
}

static void an_output_that_never_ran_can_be_released(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display() || c_reference())
		skip();
	obs_output_t *output = create_output();
	obs_output_force_stop(output);
	obs_output_release(output);
}

static void an_output_that_ended_can_be_released(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display() || c_reference())
		skip();
	obs_output_t *output = create_output();
	record(output);
	obs_output_force_stop(output);
	obs_output_force_stop(output);
	obs_output_release(output);
}

static void an_output_that_ended_records_again(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display() || c_reference())
		skip();
	obs_output_t *output = create_output();
	record(output);
	obs_output_force_stop(output);
	record(output);
	obs_output_release(output);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	alarm(30); /* a start or a release that never returns */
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
		cmocka_unit_test(an_output_that_never_ran_can_be_released),
		cmocka_unit_test(an_output_that_ended_can_be_released),
		cmocka_unit_test(an_output_that_ended_records_again),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
