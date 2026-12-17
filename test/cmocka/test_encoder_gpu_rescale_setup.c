/*
 * Characterization of maybe_set_up_gpu_rescale(), the procedure that gives a
 * starting encoder its GPU rescaled video (#7077), moved verbatim into
 * libobs/obs-encoder-gpu-rescale-setup.c.h before its Rust port. Its
 * decisions (wanted, target, matches) are pinned by
 * test_encoder_gpu_rescale_steps; the race between two encoders creating the
 * same mix by test_encoder_rescale_mix_race. This test pins what the
 * procedure does with them, through the public API on real libobs:
 *
 * - no GPU rescale requested: the encoder keeps the canvas video;
 * - a target an existing mix already produces: the encoder uses that mix;
 * - a new target: a new mix with the target's size, format, colorspace and
 *   range, shared by every encoder that asks for the same target;
 * - each encoder gets its original video back when it stops (that half is
 *   maybe_clear_encoder_core_video_mix()), so what the setup saved as the
 *   original video is visible: the canvas video, and never an
 *   encoder-only mix the encoder was attached to.
 *
 * Core video needs a graphics module and libobs needs an X display on
 * Linux, so the cases run under xvfb-run and skip without a display.
 */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>

#include <obs.h>
#include <util/platform.h>

#define FPS 30
#define BASE 64
#define STOP_WAIT_MS 5000

/* ------------------------------------------------------------------------ */
/* A video encoder that drops every frame, and an encoded output that      */
/* starts it, as real outputs do.                                          */

static const char *venc_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "rescale setup test encoder";
}

static void *venc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void venc_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool venc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received_packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(frame);
	UNUSED_PARAMETER(packet);
	*received_packet = false;
	return true;
}

static struct obs_encoder_info venc_info = {
	.id = "test_rescale_setup_venc",
	.type = OBS_ENCODER_VIDEO,
	.codec = "h264",
	.get_name = venc_name,
	.create = venc_create,
	.destroy = venc_destroy,
	.encode = venc_encode,
};

static const char *out_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "rescale setup test output";
}

static void *out_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	return output;
}

static void out_destroy(void *data)
{
	UNUSED_PARAMETER(data);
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
	UNUSED_PARAMETER(ts);
	obs_output_end_data_capture(data);
}

static void out_packet(void *data, struct encoder_packet *packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
}

static struct obs_output_info out_info = {
	.id = "test_rescale_setup_output",
	.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
	.encoded_video_codecs = "h264",
	.get_name = out_name,
	.create = out_create,
	.destroy = out_destroy,
	.start = out_start,
	.stop = out_stop,
	.encoded_packet = out_packet,
};

/* ------------------------------------------------------------------------ */

static bool core_ready;

static int setup(void **state)
{
	UNUSED_PARAMETER(state);
	const char *display = getenv("DISPLAY");
	if (!display || !*display || !obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "no display or no core: the cases skip\n");
		return 0;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = FPS,
		.fps_den = 1,
		.base_width = BASE,
		.base_height = BASE,
		.output_width = BASE,
		.output_height = BASE,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "no core video: the cases skip\n");
		return 0;
	}

	obs_register_encoder(&venc_info);
	obs_register_output(&out_info);
	core_ready = true;
	return 0;
}

static int teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (obs_initialized())
		obs_shutdown();
	return 0;
}

struct run {
	obs_encoder_t *encoder;
	obs_output_t *output;
};

static struct run run_create(enum obs_scale_type scale_type, uint32_t width, uint32_t height)
{
	struct run run;
	run.encoder = obs_video_encoder_create("test_rescale_setup_venc", "venc", NULL, NULL);
	obs_encoder_set_gpu_scale_type(run.encoder, scale_type);
	if (width || height)
		obs_encoder_set_scaled_size(run.encoder, width, height);
	obs_encoder_set_video(run.encoder, obs_get_video());

	run.output = obs_output_create("test_rescale_setup_output", "out", NULL, NULL);
	obs_output_set_video_encoder(run.output, run.encoder);
	return run;
}

static void run_start(struct run *run)
{
	assert_true(obs_output_start(run->output));
}

/* The encoder lets its mix go on the output's end-capture thread: wait for
 * it before looking at the encoder's video. */
static void run_stop(struct run *run)
{
	obs_output_force_stop(run->output);
	for (int i = 0; i < STOP_WAIT_MS && (obs_output_active(run->output) || obs_encoder_active(run->encoder)); i++)
		os_sleep_ms(1);
	if (obs_output_active(run->output) || obs_encoder_active(run->encoder)) {
		fprintf(stderr, "the output or its encoder did not stop in %d ms\n", STOP_WAIT_MS);
		fail();
	}
}

static void run_release(struct run *run)
{
	obs_output_release(run->output);
	obs_encoder_release(run->encoder);
}

static void assert_video(video_t *video, uint32_t width, uint32_t height, enum video_format format,
			 enum video_colorspace colorspace, enum video_range_type range)
{
	assert_non_null(video);
	const struct video_output_info *info = video_output_get_info(video);
	assert_non_null(info);
	assert_int_equal(info->width, width);
	assert_int_equal(info->height, height);
	assert_int_equal(info->format, format);
	assert_int_equal(info->colorspace, colorspace);
	assert_int_equal(info->range, range);
}

/* ------------------------------------------------------------------------ */

static void no_gpu_rescale_keeps_canvas_video(void **state)
{
	UNUSED_PARAMETER(state);
	if (!core_ready)
		skip();

	/* A scaled size without a GPU scale type is CPU scaling. */
	struct run run = run_create(OBS_SCALE_DISABLE, 32, 32);
	run_start(&run);
	assert_ptr_equal(obs_encoder_video(run.encoder), obs_get_video());
	assert_ptr_equal(obs_encoder_parent_video(run.encoder), obs_get_video());
	run_stop(&run);
	assert_ptr_equal(obs_encoder_video(run.encoder), obs_get_video());
	run_release(&run);
}

static void target_of_canvas_mix_reuses_it(void **state)
{
	UNUSED_PARAMETER(state);
	if (!core_ready)
		skip();

	/* The canvas mix already makes 64x64 NV12 709 partial with bicubic. */
	struct run run = run_create(OBS_SCALE_BICUBIC, BASE, BASE);
	run_start(&run);
	assert_ptr_equal(obs_encoder_video(run.encoder), obs_get_video());
	run_stop(&run);
	assert_ptr_equal(obs_encoder_video(run.encoder), obs_get_video());

	/* Its reference did not free the canvas mix. */
	assert_video(obs_get_video(), BASE, BASE, VIDEO_FORMAT_NV12, VIDEO_CS_709, VIDEO_RANGE_PARTIAL);
	run_release(&run);
}

static void other_scale_type_gets_its_own_mix(void **state)
{
	UNUSED_PARAMETER(state);
	if (!core_ready)
		skip();

	/* Same output as the canvas mix, but a mix matches only with the
	 * encoder's scale type. */
	struct run run = run_create(OBS_SCALE_LANCZOS, BASE, BASE);
	run_start(&run);
	video_t *video = obs_encoder_video(run.encoder);
	assert_ptr_not_equal(video, obs_get_video());
	assert_video(video, BASE, BASE, VIDEO_FORMAT_NV12, VIDEO_CS_709, VIDEO_RANGE_PARTIAL);
	run_stop(&run);
	assert_ptr_equal(obs_encoder_video(run.encoder), obs_get_video());
	run_release(&run);
}

static void scaled_size_gets_new_mix(void **state)
{
	UNUSED_PARAMETER(state);
	if (!core_ready)
		skip();

	struct run run = run_create(OBS_SCALE_BICUBIC, 32, 16);
	run_start(&run);
	video_t *video = obs_encoder_video(run.encoder);
	assert_ptr_not_equal(video, obs_get_video());
	assert_ptr_equal(obs_encoder_parent_video(run.encoder), video);
	assert_video(video, 32, 16, VIDEO_FORMAT_NV12, VIDEO_CS_709, VIDEO_RANGE_PARTIAL);
	run_stop(&run);
	assert_ptr_equal(obs_encoder_video(run.encoder), obs_get_video());
	run_release(&run);
}

static void preferred_format_alone_gets_new_mix(void **state)
{
	UNUSED_PARAMETER(state);
	if (!core_ready)
		skip();

	struct run run = run_create(OBS_SCALE_BICUBIC, 0, 0);
	obs_encoder_set_preferred_video_format(run.encoder, VIDEO_FORMAT_I420);
	obs_encoder_set_preferred_color_space(run.encoder, VIDEO_CS_601);
	obs_encoder_set_preferred_range(run.encoder, VIDEO_RANGE_FULL);
	run_start(&run);
	video_t *video = obs_encoder_video(run.encoder);
	assert_ptr_not_equal(video, obs_get_video());
	assert_video(video, BASE, BASE, VIDEO_FORMAT_I420, VIDEO_CS_601, VIDEO_RANGE_FULL);
	run_stop(&run);
	assert_ptr_equal(obs_encoder_video(run.encoder), obs_get_video());
	run_release(&run);
}

static void same_target_shares_one_mix(void **state)
{
	UNUSED_PARAMETER(state);
	if (!core_ready)
		skip();

	struct run a = run_create(OBS_SCALE_BICUBIC, 32, 32);
	struct run b = run_create(OBS_SCALE_BICUBIC, 32, 32);
	struct run c = run_create(OBS_SCALE_BICUBIC, 16, 16);
	run_start(&a);
	run_start(&b);
	run_start(&c);

	video_t *shared = obs_encoder_video(a.encoder);
	assert_ptr_not_equal(shared, obs_get_video());
	assert_ptr_equal(obs_encoder_video(b.encoder), shared);
	assert_ptr_not_equal(obs_encoder_video(c.encoder), shared);
	assert_ptr_not_equal(obs_encoder_video(c.encoder), obs_get_video());
	assert_video(obs_encoder_video(c.encoder), 16, 16, VIDEO_FORMAT_NV12, VIDEO_CS_709, VIDEO_RANGE_PARTIAL);

	/* A's reference let go, B's keeps the mix. */
	run_stop(&a);
	assert_ptr_equal(obs_encoder_video(a.encoder), obs_get_video());
	assert_ptr_equal(obs_encoder_video(b.encoder), shared);
	assert_video(shared, 32, 32, VIDEO_FORMAT_NV12, VIDEO_CS_709, VIDEO_RANGE_PARTIAL);

	/* A started again joins B's mix rather than making another. */
	run_start(&a);
	assert_ptr_equal(obs_encoder_video(a.encoder), shared);

	run_stop(&a);
	run_stop(&b);
	run_stop(&c);
	assert_ptr_equal(obs_encoder_video(a.encoder), obs_get_video());
	assert_ptr_equal(obs_encoder_video(b.encoder), obs_get_video());
	assert_ptr_equal(obs_encoder_video(c.encoder), obs_get_video());
	run_release(&a);
	run_release(&b);
	run_release(&c);
}

static void original_video_is_never_an_encoder_only_mix(void **state)
{
	UNUSED_PARAMETER(state);
	if (!core_ready)
		skip();

	/* A holds an encoder-only 32x32 mix. */
	struct run a = run_create(OBS_SCALE_BICUBIC, 32, 32);
	run_start(&a);
	video_t *a_mix = obs_encoder_video(a.encoder);
	assert_ptr_not_equal(a_mix, obs_get_video());

	/* B starts once from the canvas, so it saves the canvas video. */
	struct run b = run_create(OBS_SCALE_BICUBIC, 16, 16);
	run_start(&b);
	run_stop(&b);
	assert_ptr_equal(obs_encoder_video(b.encoder), obs_get_video());

	/* B attached to A's encoder-only mix: its next start leaves the saved
	 * video alone, and its stop gives it the canvas video, not A's mix. */
	obs_encoder_set_video(b.encoder, a_mix);
	assert_ptr_equal(obs_encoder_video(b.encoder), a_mix);
	run_start(&b);
	video_t *b_mix = obs_encoder_video(b.encoder);
	assert_ptr_not_equal(b_mix, a_mix);
	assert_ptr_not_equal(b_mix, obs_get_video());
	assert_video(b_mix, 16, 16, VIDEO_FORMAT_NV12, VIDEO_CS_709, VIDEO_RANGE_PARTIAL);
	run_stop(&b);
	assert_ptr_equal(obs_encoder_video(b.encoder), obs_get_video());

	run_stop(&a);
	assert_ptr_equal(obs_encoder_video(a.encoder), obs_get_video());
	run_release(&a);
	run_release(&b);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(no_gpu_rescale_keeps_canvas_video),
		cmocka_unit_test(target_of_canvas_mix_reuses_it),
		cmocka_unit_test(other_scale_type_gets_its_own_mix),
		cmocka_unit_test(scaled_size_gets_new_mix),
		cmocka_unit_test(preferred_format_alone_gets_new_mix),
		cmocka_unit_test(same_target_shares_one_mix),
		cmocka_unit_test(original_video_is_never_an_encoder_only_mix),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
