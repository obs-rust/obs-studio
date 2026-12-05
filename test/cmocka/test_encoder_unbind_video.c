/* Actual-library characterization of obs_encoder_unbind_video() and
 * obs_encoder_rebind_video() (#6166). Both are hidden in libobs, so the cases
 * reach them the one way libobs calls them: obs_reset_video() unbinds every
 * video encoder from the mixes it frees and rebinds it to the new mix of the
 * same canvas.
 *
 * Pinned here, on real encoders and real video outputs:
 * - an idle encoder bound to the main video follows it to the new one, with
 *   the timebase of the new frame rate, and its original_video (what a GPU
 *   rescaled encoder returns to on shutdown) is cleared;
 * - an encoder that was never given a video stays without one;
 * - an encoder bound to a video_t of its own, outside the mixes, keeps it
 *   and its timebase;
 * - the same reset run twice moves the encoder each time.
 * test_encoder_video_reset covers the initialized-but-unstarted shutdown,
 * the frame rate divisor and the refusal while an output is starting.
 *
 * Core video needs a graphics module, and libobs needs an X display on Linux,
 * so the cases skip without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

#define ENCODER_ID "test_unbind_video_encoder"

static int obs_up;

static const char *enc_name(void *type_data)
{
	(void)type_data;
	return "unbind video encoder";
}

static void *enc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	return encoder;
}

static void enc_destroy(void *data)
{
	(void)data;
}

static bool enc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received_packet)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received_packet = false;
	return true;
}

static int reset_video(uint32_t width, uint32_t height, uint32_t fps_num, uint32_t fps_den)
{
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = fps_num,
		.fps_den = fps_den,
		.base_width = width,
		.base_height = height,
		.output_width = width,
		.output_height = height,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	return obs_reset_video(&ovi);
}

static void reset_to(uint32_t width, uint32_t height, uint32_t fps_num, uint32_t fps_den)
{
	int ret = reset_video(width, height, fps_num, fps_den);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video(%ux%u at %u/%u) failed: %d\n", width, height, fps_num, fps_den, ret);
		fail();
	}
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up)
		return 0;
	struct obs_encoder_info info = {
		.id = ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = enc_name,
		.create = enc_create,
		.destroy = enc_destroy,
		.encode = enc_encode,
	};
	obs_register_encoder(&info);
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

static int fixture_setup(void **state)
{
	*state = NULL;
	if (!obs_up)
		return 0;
	int ret = reset_video(64, 64, 30, 1);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video(64x64) failed: %d\n", ret);
		return -1;
	}
	obs_encoder_t *encoder = obs_video_encoder_create(ENCODER_ID, "unbind venc", NULL, NULL);
	if (!encoder)
		return -1;
	*state = encoder;
	return 0;
}

static int fixture_teardown(void **state)
{
	obs_encoder_release(*state);
	return 0;
}

static void expect_binding(obs_encoder_t *encoder, video_t *media, uint32_t num, uint32_t den, const char *what)
{
	if (encoder->media != media) {
		fprintf(stderr, "%s: the encoder holds video_t %p, expected %p\n", what, (void *)encoder->media,
			(void *)media);
		fail();
	}
	if (encoder->timebase_num != num || encoder->timebase_den != den) {
		fprintf(stderr, "%s: timebase %u/%u, expected %u/%u\n", what, encoder->timebase_num,
			encoder->timebase_den, num, den);
		fail();
	}
	assert_false(encoder->initialized);
	assert_null(encoder->fps_override);
}

static void idle_encoder_follows_the_main_video(void **state)
{
	if (!obs_up)
		skip();
	obs_encoder_t *encoder = *state;

	obs_encoder_set_video(encoder, obs_get_video());
	expect_binding(encoder, obs_get_video(), 1, 30, "before the reset");

	/* What a GPU rescaled encoder keeps after its shutdown put the main
	 * video back as its media. */
	encoder->original_video = obs_get_video();

	reset_to(128, 72, 60000, 1001);
	expect_binding(encoder, obs_get_video(), 1001, 60000, "after resetting to 60000/1001");
	assert_null(encoder->original_video);

	reset_to(64, 64, 25, 1);
	expect_binding(encoder, obs_get_video(), 1, 25, "after resetting to 25/1");
	assert_null(encoder->original_video);
}

static void encoder_without_video_stays_without(void **state)
{
	if (!obs_up)
		skip();
	obs_encoder_t *encoder = *state;

	assert_null(encoder->media);
	encoder->timebase_num = 7;
	encoder->timebase_den = 9;

	reset_to(128, 72, 60000, 1001);
	expect_binding(encoder, NULL, 7, 9, "after the reset");
}

static void encoder_on_its_own_video_keeps_it(void **state)
{
	if (!obs_up)
		skip();
	obs_encoder_t *encoder = *state;

	struct video_output_info info = {.name = "unbind-own",
					 .format = VIDEO_FORMAT_NV12,
					 .fps_num = 24,
					 .fps_den = 1,
					 .width = 64,
					 .height = 64,
					 .cache_size = 1};
	video_t *own = NULL;
	assert_int_equal(video_output_open(&own, &info), VIDEO_OUTPUT_SUCCESS);

	obs_encoder_set_video(encoder, own);
	encoder->original_video = own;
	expect_binding(encoder, own, 1, 24, "before the reset");

	reset_to(128, 72, 60000, 1001);
	expect_binding(encoder, own, 1, 24, "after the reset");
	assert_ptr_equal(encoder->original_video, own);

	obs_encoder_set_video(encoder, NULL);
	encoder->original_video = NULL;
	video_output_close(own);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(idle_encoder_follows_the_main_video, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(encoder_without_video_stays_without, fixture_setup, fixture_teardown),
		cmocka_unit_test_setup_teardown(encoder_on_its_own_video_keeps_it, fixture_setup, fixture_teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
