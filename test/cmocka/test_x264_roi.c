/* A region of interest that moves costs no memory (obs-rust/obs-studio#8164).
 *
 * obs_x264 turns the regions into a map with one value for each block of the
 * picture. A region can change with every frame, for example to follow a face.
 * The encoder made a new map for each change and lost the one before.
 *
 * The real encoder runs here on the video of libobs, which needs a display on
 * Linux: the cases skip without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs-module.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

#define FPS 60
#define SIZE 128
#define PACKETS 60

/* An output that moves the region with each packet it gets. */
struct mover {
	obs_output_t *output;
	bool moves;
	volatile long packets;
	os_event_t *done;
};

static struct mover mover;

static const char *mover_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "mover";
}

static void *mover_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	mover.output = output;
	return &mover;
}

static void mover_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool mover_start(void *data)
{
	UNUSED_PARAMETER(data);
	return obs_output_can_begin_data_capture(mover.output, 0) && obs_output_initialize_encoders(mover.output, 0) &&
	       obs_output_begin_data_capture(mover.output, 0);
}

static void mover_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(ts);
	obs_output_end_data_capture(mover.output);
}

static void set_region(obs_encoder_t *encoder, uint32_t left)
{
	const struct obs_encoder_roi roi = {.top = 0,
					    .bottom = SIZE,
					    .left = left,
					    .right = left + 32,
					    .priority = 0.5f};
	obs_encoder_clear_roi(encoder);
	assert_true(obs_encoder_add_roi(encoder, &roi));
}

static void mover_packet(void *data, struct encoder_packet *packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
	const long number = os_atomic_inc_long(&mover.packets);
	if (mover.moves && number < PACKETS)
		set_region(obs_output_get_video_encoder(mover.output), (uint32_t)number % 6 * 16);
	if (number == PACKETS)
		os_event_signal(mover.done);
}

static struct obs_output_info mover_info = {
	.id = "test_mover",
	.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
	.get_name = mover_name,
	.create = mover_create,
	.destroy = mover_destroy,
	.start = mover_start,
	.stop = mover_stop,
	.encoded_packet = mover_packet,
};

/* The allocations that are left after an encoder has come and gone. */
static long left_after_encoding(bool moves)
{
	const long before = bnum_allocs();

	mover.moves = moves;
	os_atomic_set_long(&mover.packets, 0);
	os_event_reset(mover.done);

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "preset", "ultrafast");
	obs_data_set_string(settings, "tune", "zerolatency");
	obs_encoder_t *encoder = obs_video_encoder_create("obs_x264", "encoder", settings, NULL);
	obs_data_release(settings);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, obs_get_video());

	obs_output_t *output = obs_output_create("test_mover", "output", NULL, NULL);
	assert_non_null(output);
	obs_output_set_video_encoder(output, encoder);
	set_region(encoder, 0);
	assert_true(obs_output_start(output));
	assert_int_equal(os_event_timedwait(mover.done, 30000), 0);
	obs_output_stop(output);
	for (int i = 0; i < 500 && obs_output_active(output); i++)
		os_sleep_ms(10);
	assert_false(obs_output_active(output));
	obs_output_release(output);
	obs_encoder_release(encoder);
	obs_wait_for_destroy_queue();

	return bnum_allocs() - before;
}

static bool have_display(void)
{
	const char *display = getenv("DISPLAY");
	return display && *display;
}

static void a_moving_region_leaves_nothing_behind(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		skip();

	left_after_encoding(false); /* what libobs keeps from its first use */
	const long still = left_after_encoding(false);
	const long moving = left_after_encoding(true);
	fprintf(stderr, "allocations left: %ld with a region that stays, %ld with one that moves %d times\n", still,
		moving, PACKETS - 1);
	/* libobs does other work meanwhile, so a few more or less say nothing */
	assert_true(moving < still + PACKETS / 4);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	os_event_init(&mover.done, OS_EVENT_TYPE_MANUAL);
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = FPS,
		.fps_den = 1,
		.base_width = SIZE,
		.base_height = SIZE,
		.output_width = SIZE,
		.output_height = SIZE,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS)
		return -1;
	obs_register_output(&mover_info);
	obs_module_t *x264;
	if (obs_open_module(&x264, X264_MODULE_PATH, X264_DATA_PATH) != MODULE_SUCCESS)
		return -1;
	return obs_init_module(x264) ? 0 : -1;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (!have_display())
		return 0;
	obs_shutdown();
	os_event_destroy(mover.done);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_moving_region_leaves_nothing_behind),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
