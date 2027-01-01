/* #7707: obs_view_remove() detaches the video encoders on the view's video_t
 * (#8378), but an encoder with a frame rate divisor also holds a child
 * video_t that video_output_create_with_frame_rate_divisor() made from the
 * view's one. obs_encoder_video() returns that child first, so after the
 * graphics thread freed the view's mix it still returned a video_t whose
 * parent was freed memory, and starting the encoder connected to it. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define VIEW_ENCODER_ID "test_view_remove_fps_encoder"
#define TIMEOUT_MS 5000

static int obs_up;
static volatile long ticks;

static const char *view_encoder_name(void *unused)
{
	(void)unused;
	return "view video encoder";
}

static void *view_encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bzalloc(1);
}

static void view_encoder_destroy(void *data)
{
	bfree(data);
}

static bool view_encoder_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet,
				bool *received_packet)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received_packet = false;
	return true;
}

static void register_view_encoder(void)
{
	struct obs_encoder_info info = {
		.id = VIEW_ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = view_encoder_name,
		.create = view_encoder_create,
		.destroy = view_encoder_destroy,
		.encode = view_encoder_encode,
	};
	obs_register_encoder(&info);
}

static int reset_video_64(void)
{
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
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
	return obs_reset_video(&ovi);
}

static void count_tick(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	os_atomic_inc_long(&ticks);
}

/* Waits until the graphics thread has run a few more frames, so that it has
 * freed the mix of a removed view (output_frames() frees it after the tick). */
static void wait_frames(long count)
{
	long target = os_atomic_load_long(&ticks) + count;
	uint64_t deadline = os_gettime_ns() + (uint64_t)TIMEOUT_MS * 1000000ULL;
	while (os_atomic_load_long(&ticks) < target && os_gettime_ns() < deadline)
		os_sleep_ms(5);
	assert_true(os_atomic_load_long(&ticks) >= target);
}

static void view_remove_frees_encoder_fps_override(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_view_t *view = obs_view_create();
	assert_non_null(view);
	struct obs_video_info ovi;
	assert_true(obs_get_video_info(&ovi));
	ovi.output_width = 32;
	ovi.output_height = 16;
	video_t *view_video = obs_view_add2(view, &ovi);
	assert_non_null(view_video);
	video_t *main_video = obs_get_video();
	assert_non_null(main_video);

	obs_encoder_t *view_enc = obs_video_encoder_create(VIEW_ENCODER_ID, "view encoder", NULL, NULL);
	obs_encoder_t *main_enc = obs_video_encoder_create(VIEW_ENCODER_ID, "main encoder", NULL, NULL);
	assert_non_null(view_enc);
	assert_non_null(main_enc);
	assert_true(obs_encoder_set_frame_rate_divisor(view_enc, 2));
	assert_true(obs_encoder_set_frame_rate_divisor(main_enc, 2));
	obs_encoder_set_video(view_enc, view_video);
	obs_encoder_set_video(main_enc, main_video);

	/* The divisor gives each encoder a child of the video it was given. */
	video_t *view_child = obs_encoder_video(view_enc);
	assert_non_null(view_child);
	assert_ptr_not_equal(view_child, view_video);
	assert_ptr_equal(obs_encoder_parent_video(view_enc), view_video);
	video_t *main_child = obs_encoder_video(main_enc);
	assert_non_null(main_child);
	assert_ptr_not_equal(main_child, main_video);

	obs_view_remove(view);
	video_t *left = obs_encoder_video(view_enc);
	video_t *left_parent = obs_encoder_parent_video(view_enc);
	obs_view_destroy(view);
	wait_frames(5);

	if (left != NULL) {
		obs_encoder_release(view_enc);
		obs_encoder_release(main_enc);
		fail_msg(
			"obs_view_remove() returned with the encoder still on %p, a child of the view's video_t (parent now %p)",
			(void *)left, (void *)left_parent);
	}

	/* Detached: no video, the divisor kept for the next one. */
	assert_null(obs_encoder_video(view_enc));
	assert_null(obs_encoder_parent_video(view_enc));
	assert_int_equal(obs_encoder_get_frame_rate_divisor(view_enc), 2);
	assert_int_equal(obs_encoder_get_width(view_enc), 0);
	assert_int_equal(obs_encoder_get_height(view_enc), 0);

	/* Given a live video again, it gets a new child of that one. */
	obs_encoder_set_video(view_enc, main_video);
	video_t *new_child = obs_encoder_video(view_enc);
	assert_non_null(new_child);
	assert_ptr_not_equal(new_child, main_video);
	assert_ptr_equal(obs_encoder_parent_video(view_enc), main_video);
	assert_int_equal(obs_encoder_get_width(view_enc), 64);
	assert_int_equal(obs_encoder_get_height(view_enc), 64);

	/* An encoder on the main canvas keeps its child. */
	assert_ptr_equal(obs_encoder_video(main_enc), main_child);
	assert_ptr_equal(obs_encoder_parent_video(main_enc), main_video);

	obs_encoder_release(view_enc);
	obs_encoder_release(main_enc);
}

static int group_setup(void **state)
{
	(void)state;
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up)
		return 0;
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed\n");
		return -1;
	}
	register_view_encoder();
	obs_add_tick_callback(count_tick, NULL);
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_remove_tick_callback(count_tick, NULL);
		obs_shutdown();
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(view_remove_frees_encoder_fps_override),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
