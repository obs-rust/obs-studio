/* On which frame an active encoder applies new settings, through
 * handle_encoder_group_reconfigure_request() (#6704).
 *
 * receive_video() runs handle_encoder_group_reconfigure_request() before
 * each frame of a video encoder. An encoder outside a group does nothing
 * there: obs_encoder_update() on the active encoder sets
 * reconfigure_requested itself, and the next frame applies it. An encoder
 * in a group takes the group's new request on the next frame, which also
 * proposes the group's next shared frame (one frame on, at frame rate
 * divisor 1), and applies it on that shared frame: one frame later than an
 * ungrouped encoder.
 *
 * The test encoder updates itself from inside its encode() of one frame
 * (on the video thread, so no frame races the update) and records the pts
 * of each frame encoded right after its update callback ran. Core video
 * needs a graphics module and libobs needs an X display on Linux, so the
 * test skips without one (run under xvfb-run).
 * test_encoder_group_reconfig_walk covers groups of two and three. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define VENC_ID "test_group_reconfigure_request_encoder"
#define OUTPUT_ID "test_group_reconfigure_request_output"
#define WIDTH 64
#define FPS 30
#define UPDATE_FRAME 5
#define MAX_APPLIED 4
#define WAIT_MS 5000

struct venc {
	obs_encoder_t *encoder;
	volatile long frames;
	volatile long long update_pts;
	volatile long num_applied;
	int64_t applied[MAX_APPLIED];
	bool pending;
	long long bitrate;
};

static uint8_t packet_byte;

static const char *test_name(void *type_data)
{
	(void)type_data;
	return "group reconfigure request test";
}

static void *venc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	struct venc *v = bzalloc(sizeof(*v));
	v->encoder = encoder;
	v->bitrate = obs_data_get_int(settings, "bitrate");
	v->update_pts = -1;
	return v;
}

static void venc_destroy(void *data)
{
	bfree(data);
}

/* do_encode() calls it on the video thread, just before encode(). */
static bool venc_update(void *data, obs_data_t *settings)
{
	struct venc *v = data;
	v->bitrate = obs_data_get_int(settings, "bitrate");
	v->pending = true;
	return true;
}

static bool venc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	struct venc *v = data;

	if (v->pending) {
		long n = os_atomic_load_long(&v->num_applied);
		if (n < MAX_APPLIED) {
			v->applied[n] = frame->pts;
			os_atomic_set_long(&v->num_applied, n + 1);
		}
		v->pending = false;
	}

	if (os_atomic_load_long(&v->frames) == UPDATE_FRAME) {
		obs_data_t *settings = obs_data_create();
		obs_data_set_int(settings, "bitrate", 2000);
		v->update_pts = frame->pts;
		obs_encoder_update(v->encoder, settings);
		obs_data_release(settings);
	}

	packet->data = &packet_byte;
	packet->size = 1;
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->type = OBS_ENCODER_VIDEO;
	packet->keyframe = os_atomic_load_long(&v->frames) == 0;
	*received = true;
	os_atomic_inc_long(&v->frames);
	return true;
}

static bool venc_extra_data(void *data, uint8_t **extra_data, size_t *size)
{
	(void)data;
	*extra_data = &packet_byte;
	*size = 1;
	return true;
}

static void *out_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void out_destroy(void *data)
{
	(void)data;
}

static bool out_start(void *data)
{
	obs_output_t *output = data;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	if (!obs_output_initialize_encoders(output, 0))
		return false;
	return obs_output_begin_data_capture(output, 0);
}

static void out_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_output_end_data_capture(data);
}

static void out_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static int group_setup(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = FPS,
		.fps_den = 1,
		.base_width = WIDTH,
		.base_height = WIDTH,
		.output_width = WIDTH,
		.output_height = WIDTH,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	assert_int_equal(obs_reset_video(&ovi), OBS_VIDEO_SUCCESS);

	struct obs_encoder_info venc = {
		.id = VENC_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = test_name,
		.create = venc_create,
		.destroy = venc_destroy,
		.encode = venc_encode,
		.update = venc_update,
		.get_extra_data = venc_extra_data,
	};
	obs_register_encoder(&venc);

	struct obs_output_info out = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED | OBS_OUTPUT_MULTI_TRACK_VIDEO,
		.get_name = test_name,
		.create = out_create,
		.destroy = out_destroy,
		.start = out_start,
		.stop = out_stop,
		.encoded_packet = out_packet,
	};
	obs_register_output(&out);
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

/* What the encoder recorded, copied before the output stops: the stop
 * shuts the encoder down, which frees its data. */
struct result {
	long frames;
	long long update_pts;
	long num_applied;
	int64_t applied[MAX_APPLIED];
	long long bitrate;
};

static bool wait_for(struct venc *v, long frames)
{
	for (int t = 0; t < WAIT_MS / 10; t++) {
		if (os_atomic_load_long(&v->frames) >= frames)
			return true;
		os_sleep_ms(10);
	}
	return false;
}

/* Runs one encoder, in a group or not, until UPDATE_FRAME + 8 frames are
 * encoded: the update on frame UPDATE_FRAME, its apply, and frames after it
 * that must not apply again. */
static struct result run_encoder(bool grouped)
{
	obs_encoder_group_t *group = NULL;
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "bitrate", 1000);
	obs_encoder_t *encoder = obs_video_encoder_create(VENC_ID, "venc", settings, NULL);
	obs_data_release(settings);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, obs_get_video());
	if (grouped) {
		group = obs_encoder_group_create();
		assert_non_null(group);
		assert_true(obs_encoder_set_group(encoder, group));
	}
	obs_output_t *output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	assert_non_null(output);
	obs_output_set_video_encoder2(output, encoder, 0);

	assert_true(obs_output_start(output));
	struct venc *v = obs_obj_get_data(encoder);
	bool done = wait_for(v, UPDATE_FRAME + 8);

	struct result r = {
		.frames = os_atomic_load_long(&v->frames),
		.update_pts = v->update_pts,
		.num_applied = os_atomic_load_long(&v->num_applied),
		.bitrate = v->bitrate,
	};
	for (long k = 0; k < r.num_applied && k < MAX_APPLIED; k++)
		r.applied[k] = v->applied[k];

	obs_output_stop(output);
	for (int i = 0; i < 300 && obs_output_active(output); i++)
		os_sleep_ms(10);
	obs_output_release(output);
	obs_encoder_release(encoder);
	if (group)
		obs_encoder_group_destroy(group);

	fprintf(stderr, "%s: %ld frames, update on pts %lld, applied %ld time(s):", grouped ? "grouped" : "ungrouped",
		r.frames, r.update_pts, r.num_applied);
	for (long k = 0; k < r.num_applied && k < MAX_APPLIED; k++)
		fprintf(stderr, " %lld", (long long)r.applied[k]);
	fprintf(stderr, "\n");

	assert_true(done);
	return r;
}

/* Outside a group the update applies on the next frame. */
static void ungrouped_update_applies_on_the_next_frame(void **state)
{
	(void)state;
	struct result r = run_encoder(false);
	assert_true(r.update_pts >= 0);
	assert_int_equal(r.num_applied, 1);
	assert_int_equal(r.applied[0], r.update_pts + 1);
	assert_int_equal(r.bitrate, 2000);
}

/* In a group the next frame takes the request and proposes the shared
 * frame after it, where the update applies. */
static void grouped_update_applies_on_the_shared_frame(void **state)
{
	(void)state;
	struct result r = run_encoder(true);
	assert_true(r.update_pts >= 0);
	assert_int_equal(r.num_applied, 1);
	assert_int_equal(r.applied[0], r.update_pts + 2);
	assert_int_equal(r.bitrate, 2000);
}

int main(void)
{
	if (!getenv("DISPLAY"))
		return 77; /* Run with xvfb-run on headless Linux hosts. */
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(ungrouped_update_applies_on_the_next_frame),
		cmocka_unit_test(grouped_update_applies_on_the_shared_frame),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
