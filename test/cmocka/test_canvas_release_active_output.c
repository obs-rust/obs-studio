/* #7707: outputs and encoders on a canvas's video_t when the canvas goes.
 * The last obs_canvas_release() freed the canvas's mix at once. Outputs and
 * encoders that were given the canvas's video_t kept the freed pointer, so
 * their size getters read freed memory, and a texture encoder still active
 * on the canvas left the mix's GPU encode thread running, with its encode
 * pool, after the mix was gone. After the release they must hold no video_t,
 * answer 0 for their size, refuse to start, and work again on a live
 * video_t.
 *
 * obs_canvas_reset_video() freed the old mix the same way while idle outputs
 * and encoders still held its video_t. After the reset they must hold the
 * canvas's new video_t, answer its size and start on it, as obs_reset_video()
 * moves the outputs and encoders of the main view and every canvas.
 *
 * The original C has the same bug, so the cases skip against
 * libobs-c-reference; OBS_TEST_C_REFERENCE_BUGS=1 runs them there. */

#ifndef _GNU_SOURCE
#define _GNU_SOURCE /* dladdr() */
#endif
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dirent.h>
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#define RAW_OUTPUT_ID "test_canvas_release_active_raw_output"
#define ENC_OUTPUT_ID "test_canvas_release_active_encoded_output"
#define ENCODER_ID "test_canvas_release_active_encoder"
#define TEX_ENCODER_ID "test_canvas_release_active_texture_encoder"
#define TIMEOUT_MS 5000

static int obs_up;
static volatile long raw_frames;
static volatile long encoded_frames;
static volatile long texture_frames;

static bool c_reference(void)
{
	Dl_info info;
	return dladdr((void *)obs_startup, &info) && info.dli_fname && strstr(info.dli_fname, "c-reference");
}

#define REQUIRE_FIXED_OBS()                                                         \
	do {                                                                        \
		if (!obs_up)                                                        \
			skip();                                                     \
		if (c_reference() && !getenv("OBS_TEST_C_REFERENCE_BUGS")) {        \
			fprintf(stderr, "skipped: the C reference has this bug\n"); \
			skip();                                                     \
		}                                                                   \
	} while (false)

static const char *raw_output_name(void *unused)
{
	(void)unused;
	return "active raw canvas output";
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
	return "active encoded canvas output";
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
	return "active canvas encoder";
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

static obs_canvas_t *canvas_64(bool gpu_conversion)
{
	struct obs_video_info ovi;
	assert_true(obs_get_video_info(&ovi));
	ovi.gpu_conversion = gpu_conversion;
	obs_canvas_t *canvas = obs_canvas_create_private("released canvas", &ovi, ACTIVATE | MIX_AUDIO);
	assert_non_null(canvas);
	assert_non_null(obs_canvas_get_video(canvas));
	return canvas;
}

/* Nothing is started: the release alone must leave no freed video_t behind. */
static void canvas_release_with_idle_output_and_encoder(void **state)
{
	(void)state;
	REQUIRE_FIXED_OBS();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_canvas_t *canvas = canvas_64(false);
	video_t *video = obs_canvas_get_video(canvas);

	obs_output_t *out = obs_output_create(RAW_OUTPUT_ID, "idle canvas output", NULL, NULL);
	obs_encoder_t *enc = obs_video_encoder_create(ENCODER_ID, "idle canvas encoder", NULL, NULL);
	assert_non_null(out);
	assert_non_null(enc);
	obs_output_set_media(out, video, NULL);
	obs_encoder_set_video(enc, video);
	assert_int_equal(obs_output_get_width(out), 64);

	obs_canvas_release(canvas);

	assert_null(obs_output_video(out));
	assert_int_equal(obs_output_get_width(out), 0);
	assert_int_equal(obs_output_get_height(out), 0);
	assert_null(obs_encoder_video(enc));
	assert_int_equal(obs_encoder_get_width(enc), 0);
	assert_int_equal(obs_encoder_get_height(enc), 0);
	assert_false(obs_output_start(out));

	obs_output_set_media(out, obs_get_video(), NULL);
	long before = os_atomic_load_long(&raw_frames);
	assert_true(obs_output_start(out));
	assert_true(wait_frames(before + 3));
	obs_output_force_stop(out);
	assert_true(wait_inactive(out));

	obs_output_release(out);
	obs_encoder_release(enc);
}

static void canvas_release_while_raw_output_active(void **state)
{
	(void)state;
	REQUIRE_FIXED_OBS();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_canvas_t *canvas = canvas_64(false);
	obs_output_t *out = obs_output_create(RAW_OUTPUT_ID, "active canvas output", NULL, NULL);
	assert_non_null(out);
	obs_output_set_media(out, obs_canvas_get_video(canvas), NULL);

	os_atomic_set_long(&raw_frames, 0);
	assert_true(obs_output_start(out));
	assert_true(wait_frames(3));

	obs_canvas_release(canvas);
	os_sleep_ms(100);

	obs_output_force_stop(out);
	assert_true(wait_inactive(out));
	assert_null(obs_output_video(out));
	assert_int_equal(obs_output_get_width(out), 0);
	assert_false(obs_output_start(out));

	obs_output_set_media(out, obs_get_video(), NULL);
	long before = os_atomic_load_long(&raw_frames);
	assert_true(obs_output_start(out));
	assert_true(wait_frames(before + 3));
	obs_output_force_stop(out);
	assert_true(wait_inactive(out));

	obs_output_release(out);
}

/* The GPU encode path: the canvas's mix runs the GPU encode thread for the
 * texture encoder. The release must stop it and free the encode pool. */
static void canvas_release_while_texture_encoder_active(void **state)
{
	(void)state;
	REQUIRE_FIXED_OBS();
	if (reset_video_64_gpu(true) != OBS_VIDEO_SUCCESS)
		skip();

	obs_canvas_t *canvas = canvas_64(true);
	obs_encoder_t *enc = obs_video_encoder_create(TEX_ENCODER_ID, "active canvas texture encoder", NULL, NULL);
	obs_output_t *out = obs_output_create(ENC_OUTPUT_ID, "active texture canvas output", NULL, NULL);
	assert_non_null(enc);
	assert_non_null(out);
	obs_encoder_set_video(enc, obs_canvas_get_video(canvas));
	obs_output_set_video_encoder(out, enc);

	os_atomic_set_long(&texture_frames, 0);
	if (!obs_output_start(out) || !wait_count(&texture_frames, 3)) {
		obs_output_force_stop(out);
		wait_inactive(out);
		obs_output_release(out);
		obs_encoder_release(enc);
		obs_canvas_release(canvas);
		fprintf(stderr, "skipped: the canvas's mix has no texture path\n");
		skip();
	}
	assert_int_equal(gpu_encode_threads(), 1);

	obs_canvas_release(canvas);
	os_sleep_ms(100);

	int left = gpu_encode_threads();
	if (left != 0)
		fail_msg("%d GPU encode thread(s) outlived the released canvas's mix", left);

	obs_output_force_stop(out);
	assert_true(wait_inactive(out));
	assert_false(obs_encoder_active(enc));
	assert_null(obs_encoder_video(enc));
	assert_false(obs_output_start(out));

	obs_encoder_set_video(enc, obs_get_video());
	long before = os_atomic_load_long(&texture_frames);
	assert_true(obs_output_start(out));
	assert_true(wait_count(&texture_frames, before + 3));
	obs_output_force_stop(out);
	assert_true(wait_inactive(out));

	obs_output_release(out);
	obs_encoder_release(enc);
}

/* Nothing runs during a canvas's video reset (an active output refuses it):
 * idle outputs and encoders on the canvas's old video_t follow it to the new
 * one, as obs_reset_video() moves them. */
static void canvas_reset_with_idle_output_and_encoder(void **state)
{
	(void)state;
	REQUIRE_FIXED_OBS();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_canvas_t *canvas = canvas_64(false);
	video_t *old_video = obs_canvas_get_video(canvas);

	obs_output_t *out = obs_output_create(RAW_OUTPUT_ID, "reset canvas output", NULL, NULL);
	obs_encoder_t *enc = obs_video_encoder_create(ENCODER_ID, "reset canvas encoder", NULL, NULL);
	assert_non_null(out);
	assert_non_null(enc);
	obs_output_set_media(out, old_video, NULL);
	obs_encoder_set_video(enc, old_video);
	assert_int_equal(obs_output_get_width(out), 64);

	struct obs_video_info ovi;
	assert_true(obs_canvas_get_video_info(canvas, &ovi));
	ovi.base_width = 32;
	ovi.base_height = 32;
	ovi.output_width = 32;
	ovi.output_height = 32;
	assert_true(obs_canvas_reset_video(canvas, &ovi));

	video_t *new_video = obs_canvas_get_video(canvas);
	assert_non_null(new_video);
	assert_ptr_equal(obs_output_video(out), new_video);
	assert_int_equal(obs_output_get_width(out), 32);
	assert_int_equal(obs_output_get_height(out), 32);
	assert_ptr_equal(obs_encoder_video(enc), new_video);
	assert_int_equal(obs_encoder_get_width(enc), 32);
	assert_int_equal(obs_encoder_get_height(enc), 32);

	long before = os_atomic_load_long(&raw_frames);
	assert_true(obs_output_start(out));
	assert_true(wait_frames(before + 3));
	obs_output_force_stop(out);
	assert_true(wait_inactive(out));

	obs_output_release(out);
	obs_encoder_release(enc);
	obs_canvas_release(canvas);
}

/* An output or encoder on another video_t is left where it is. */
static void canvas_reset_leaves_other_video(void **state)
{
	(void)state;
	REQUIRE_FIXED_OBS();
	if (reset_video_64() != OBS_VIDEO_SUCCESS)
		skip();

	obs_canvas_t *canvas = canvas_64(false);
	obs_output_t *out = obs_output_create(RAW_OUTPUT_ID, "main video output", NULL, NULL);
	obs_encoder_t *enc = obs_video_encoder_create(ENCODER_ID, "main video encoder", NULL, NULL);
	assert_non_null(out);
	assert_non_null(enc);
	obs_output_set_media(out, obs_get_video(), NULL);
	obs_encoder_set_video(enc, obs_get_video());

	struct obs_video_info ovi;
	assert_true(obs_canvas_get_video_info(canvas, &ovi));
	ovi.output_width = 32;
	ovi.output_height = 32;
	assert_true(obs_canvas_reset_video(canvas, &ovi));

	assert_ptr_equal(obs_output_video(out), obs_get_video());
	assert_ptr_equal(obs_encoder_video(enc), obs_get_video());
	assert_int_equal(obs_output_get_width(out), 64);
	assert_int_equal(obs_encoder_get_width(enc), 64);

	obs_output_release(out);
	obs_encoder_release(enc);
	obs_canvas_release(canvas);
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
		cmocka_unit_test(canvas_release_with_idle_output_and_encoder),
		cmocka_unit_test(canvas_release_while_raw_output_active),
		cmocka_unit_test(canvas_release_while_texture_encoder_active),
		cmocka_unit_test(canvas_reset_with_idle_output_and_encoder),
		cmocka_unit_test(canvas_reset_leaves_other_video),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
