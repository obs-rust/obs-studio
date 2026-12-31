/* #7707: a raw output that is still active when obs_view_remove() is called.
 * obs_view_remove() detaches the output from the view's video_t and the
 * graphics thread frees the view's mix soon after, while the output is still
 * connected to that video_t. Stopping the output afterwards, querying its
 * size and starting it again must neither touch the freed mix nor hang. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dirent.h>
#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define RAW_OUTPUT_ID "test_view_remove_active_raw_output"
#define ENC_OUTPUT_ID "test_view_remove_active_encoded_output"
#define ENCODER_ID "test_view_remove_active_encoder"
#define TEX_ENCODER_ID "test_view_remove_active_texture_encoder"
#define TIMEOUT_MS 5000

static int obs_up;
static volatile long raw_frames;
static volatile long encoded_frames;
static volatile long texture_frames;

static const char *raw_output_name(void *unused)
{
	(void)unused;
	return "active raw view output";
}

static void *raw_output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void raw_output_destroy(void *data)
{
	(void)data;
}

static bool raw_output_start(void *data)
{
	obs_output_t *output = data;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	return obs_output_begin_data_capture(output, 0);
}

static void raw_output_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_output_end_data_capture(data);
}

static void raw_output_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
	os_atomic_inc_long(&raw_frames);
}

static void register_raw_output(void)
{
	struct obs_output_info info = {
		.id = RAW_OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO,
		.get_name = raw_output_name,
		.create = raw_output_create,
		.destroy = raw_output_destroy,
		.start = raw_output_start,
		.stop = raw_output_stop,
		.raw_video = raw_output_video,
	};
	obs_register_output(&info);
}

static const char *enc_output_name(void *unused)
{
	(void)unused;
	return "active encoded view output";
}

static bool enc_output_start(void *data)
{
	obs_output_t *output = data;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	if (!obs_output_initialize_encoders(output, 0))
		return false;
	return obs_output_begin_data_capture(output, 0);
}

static void enc_output_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static const char *encoder_name(void *unused)
{
	(void)unused;
	return "active view encoder";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bzalloc(1);
}

static void encoder_destroy(void *data)
{
	bfree(data);
}

static bool encoder_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet,
			   bool *received_packet)
{
	(void)data;
	(void)frame;
	(void)packet;
	os_atomic_inc_long(&encoded_frames);
	*received_packet = false;
	return true;
}

static bool texture_encode(void *data, struct encoder_texture *texture, int64_t pts, uint64_t lock_key,
			   uint64_t *next_key, struct encoder_packet *packet, bool *received_packet)
{
	(void)data;
	(void)texture;
	(void)pts;
	(void)lock_key;
	(void)packet;
	*next_key = lock_key;
	os_atomic_inc_long(&texture_frames);
	*received_packet = false;
	return true;
}

static void register_encoded_output(void)
{
	struct obs_output_info info = {
		.id = ENC_OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
		.get_name = enc_output_name,
		.create = raw_output_create,
		.destroy = raw_output_destroy,
		.start = enc_output_start,
		.stop = raw_output_stop,
		.encoded_packet = enc_output_packet,
	};
	obs_register_output(&info);

	struct obs_encoder_info enc = {
		.id = ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = encoder_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encoder_encode,
	};
	obs_register_encoder(&enc);

	struct obs_encoder_info tex = {
		.id = TEX_ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = encoder_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode_texture2 = texture_encode,
		.caps = OBS_ENCODER_CAP_PASS_TEXTURE,
	};
	obs_register_encoder(&tex);
}

/* Threads of this process named by gpu_encode_thread() (the kernel keeps the
 * first 15 bytes of "obs gpu encode thread"). */
static int gpu_encode_threads(void)
{
	int count = 0;
	DIR *dir = opendir("/proc/self/task");
	if (!dir)
		return -1;
	struct dirent *entry;
	while ((entry = readdir(dir)) != NULL) {
		if (entry->d_name[0] == '.')
			continue;
		char path[300];
		char comm[32] = {0};
		snprintf(path, sizeof(path), "/proc/self/task/%s/comm", entry->d_name);
		FILE *file = fopen(path, "r");
		if (!file)
			continue;
		if (fgets(comm, sizeof(comm), file) && strncmp(comm, "obs gpu encode", 14) == 0)
			count++;
		fclose(file);
	}
	closedir(dir);
	return count;
}

static int reset_video_64_gpu(bool gpu_conversion)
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
		.gpu_conversion = gpu_conversion,
	};
	return obs_reset_video(&ovi);
}

static int reset_video_64(void)
{
	return reset_video_64_gpu(false);
}

static bool wait_count(volatile long *counter, long count)
{
	uint64_t deadline = os_gettime_ns() + (uint64_t)TIMEOUT_MS * 1000000ULL;
	while (os_atomic_load_long(counter) < count && os_gettime_ns() < deadline)
		os_sleep_ms(5);
	return os_atomic_load_long(counter) >= count;
}

static bool wait_frames(long count)
{
	return wait_count(&raw_frames, count);
}

static bool wait_inactive(obs_output_t *out)
{
	uint64_t deadline = os_gettime_ns() + (uint64_t)TIMEOUT_MS * 1000000ULL;
	while (obs_output_active(out) && os_gettime_ns() < deadline)
		os_sleep_ms(5);
	return !obs_output_active(out);
}

static void view_remove_while_raw_output_active(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_view_t *view = obs_view_create();
	assert_non_null(view);
	video_t *view_video = obs_view_add(view);
	assert_non_null(view_video);

	obs_output_t *out = obs_output_create(RAW_OUTPUT_ID, "active view output", NULL, NULL);
	assert_non_null(out);
	obs_output_set_media(out, view_video, NULL);

	os_atomic_set_long(&raw_frames, 0);
	assert_true(obs_output_start(out));
	assert_true(wait_frames(3));
	assert_true(obs_output_active(out));

	/* Remove the view while the output still receives its frames, then let
	 * the graphics thread run long enough to free the view-less mix. */
	obs_view_remove(view);
	obs_view_destroy(view);
	os_sleep_ms(300);

	obs_output_force_stop(out);
	uint64_t deadline = os_gettime_ns() + (uint64_t)TIMEOUT_MS * 1000000ULL;
	while (obs_output_active(out) && os_gettime_ns() < deadline)
		os_sleep_ms(5);
	assert_false(obs_output_active(out));

	assert_null(obs_output_video(out));
	assert_int_equal(obs_output_get_width(out), 0);
	assert_int_equal(obs_output_get_height(out), 0);
	assert_false(obs_output_start(out));

	/* The output works again once it is given a live video_t. */
	obs_output_set_media(out, obs_get_video(), NULL);
	long before = os_atomic_load_long(&raw_frames);
	assert_true(obs_output_start(out));
	assert_true(wait_frames(before + 3));
	obs_output_force_stop(out);
	deadline = os_gettime_ns() + (uint64_t)TIMEOUT_MS * 1000000ULL;
	while (obs_output_active(out) && os_gettime_ns() < deadline)
		os_sleep_ms(5);
	assert_false(obs_output_active(out));

	obs_output_release(out);
}

static void view_remove_while_encoder_active(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_view_t *view = obs_view_create();
	assert_non_null(view);
	video_t *view_video = obs_view_add(view);
	assert_non_null(view_video);

	obs_encoder_t *enc = obs_video_encoder_create(ENCODER_ID, "active view encoder", NULL, NULL);
	obs_output_t *out = obs_output_create(ENC_OUTPUT_ID, "active encoded view output", NULL, NULL);
	assert_non_null(enc);
	assert_non_null(out);
	obs_encoder_set_video(enc, view_video);
	obs_output_set_video_encoder(out, enc);

	os_atomic_set_long(&encoded_frames, 0);
	assert_true(obs_output_start(out));
	assert_true(wait_count(&encoded_frames, 3));
	assert_true(obs_encoder_active(enc));

	obs_view_remove(view);
	obs_view_destroy(view);
	os_sleep_ms(300);

	obs_output_force_stop(out);
	assert_true(wait_inactive(out));
	assert_false(obs_encoder_active(enc));

	assert_null(obs_encoder_video(enc));
	assert_int_equal(obs_encoder_get_width(enc), 0);
	assert_int_equal(obs_encoder_get_height(enc), 0);
	assert_false(obs_output_start(out));

	/* The encoder works again on a live video_t. */
	obs_encoder_set_video(enc, obs_get_video());
	long before = os_atomic_load_long(&encoded_frames);
	assert_true(obs_output_start(out));
	assert_true(wait_count(&encoded_frames, before + 3));
	obs_output_force_stop(out);
	assert_true(wait_inactive(out));

	obs_output_release(out);
	obs_encoder_release(enc);
}

/* The GPU encode path: the view's mix holds the texture encoder in its
 * gpu_encoders list and runs the GPU encode thread for it. Stopping the
 * encoder after the view is gone must not reach the freed mix. */
static void view_remove_while_texture_encoder_active(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (reset_video_64_gpu(true) != OBS_VIDEO_SUCCESS)
		skip();

	obs_view_t *view = obs_view_create();
	assert_non_null(view);
	video_t *view_video = obs_view_add(view);
	assert_non_null(view_video);

	obs_encoder_t *enc = obs_video_encoder_create(TEX_ENCODER_ID, "active view texture encoder", NULL, NULL);
	obs_output_t *out = obs_output_create(ENC_OUTPUT_ID, "active texture view output", NULL, NULL);
	assert_non_null(enc);
	assert_non_null(out);
	obs_encoder_set_video(enc, view_video);
	obs_output_set_video_encoder(out, enc);

	os_atomic_set_long(&texture_frames, 0);
	if (!obs_output_start(out) || !wait_count(&texture_frames, 3)) {
		obs_output_force_stop(out);
		wait_inactive(out);
		obs_output_release(out);
		obs_encoder_release(enc);
		obs_view_remove(view);
		obs_view_destroy(view);
		fprintf(stderr, "skipped: the view's mix has no texture path\n");
		skip();
	}
	assert_int_equal(gpu_encode_threads(), 1);

	obs_view_remove(view);
	obs_view_destroy(view);
	os_sleep_ms(300);

	obs_output_force_stop(out);
	assert_true(wait_inactive(out));
	assert_false(obs_encoder_active(enc));
	assert_null(obs_encoder_video(enc));
	assert_false(obs_output_start(out));

	/* No texture encoder is active, so no GPU encode thread may be left:
	 * the freed mix's thread used to keep waiting on its semaphore, with
	 * the encode pool's textures, forever. */
	int left = gpu_encode_threads();
	if (left != 0)
		fail_msg("%d GPU encode thread(s) outlived the removed view's mix", left);

	/* The encoder works again on the main mix's texture path. */
	obs_encoder_set_video(enc, obs_get_video());
	long before = os_atomic_load_long(&texture_frames);
	assert_true(obs_output_start(out));
	assert_true(wait_count(&texture_frames, before + 3));
	obs_output_force_stop(out);
	assert_true(wait_inactive(out));

	obs_output_release(out);
	obs_encoder_release(enc);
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
	register_raw_output();
	register_encoded_output();
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(view_remove_while_raw_output_active),
		cmocka_unit_test(view_remove_while_encoder_active),
		cmocka_unit_test(view_remove_while_texture_encoder_active),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
